#!/usr/bin/env bash
# Fills and hydration, end to end, on one standalone node with real guests and an S3-compatible
# store in a container as the durable origin.
#
# A guest's checkpoint is published to the store and the node forgets every copy of it; a restore
# then pages the guest's memory from the store for as long as the node does not hold it, while the
# node fills the chain into its hydration store. The fills must survive a restart of the remote
# process that runs them, a worker's death and a disk cut in the middle of a fill, and once filled
# the chain must serve the guest with the origin gone, through a remote process replaced with no
# origin at all, and through helpers that die while the daemon is away. After each, the guest
# must read back, byte for byte, what it wrote.
#
# A failed step is recorded and the run goes on to its teardown (no `set -e`); only a missing
# precondition stops it early. The last line of summary.txt is the verdict, and the exit status is
# 1 when any step failed.
#
# Environment beyond the library's: ACC_NODE_LOG (the control process's log filter).
set -uo pipefail
export LC_ALL=C
# The node's processes colour their output by default, which puts escape sequences between a
# field's name and its value and breaks every key=value read of their logs below.
export NO_COLOR=1
cd "$(dirname "$0")/.." || exit 2

usage() {
  cat <<'USAGE'
usage: scripts/hydration-acceptance.sh --image FILE --mount DIR [options]

  --image FILE                  scratch filesystem image to create; must not exist
  --mount DIR                   where it is mounted: absent or empty, at most 37 bytes
  --firecracker BINARY          the prepared Firecracker                [$AGENTRUN_FIRECRACKER]
  --kernel VMLINUX              the prepared guest kernel               [$AGENTRUN_KERNEL]
  --tools IMAGE                 the tools drive, <IMAGE>.manifest beside it [$AGENTRUN_TOOLS]
  --rootfs IMAGE                the template's plain ext4 image         [$AGENTRUN_ROOTFS]
  --probe-v4 HOST:PORT          a reachable TCP endpoint                [$AGENTRUN_PROBE_V4]
  --probe-v6 [ADDR]:PORT        a reachable TCP endpoint                [$AGENTRUN_PROBE_V6]
  --dns-resolver ADDR:PORT      a resolver over UDP and TCP             [$AGENTRUN_DNS_RESOLVER]
  --size SIZE                   scratch filesystem size                 [16G]
  --port-base PORT              first loopback port; four are used, the fourth the store's
                                                                        [2703 + 1000 x slot]
  --report-dir DIR              summary, logs and configuration         [a new /tmp directory]
  --no-build                    use the release binaries as they are
  --memory-backend device       how a restore pages its memory; device is the only value
  --rootfs-source SOURCE        image: the template image this node holds; remote: the rootfs
                                is encoded as a remote image and every guest boots from a device
                                                                        [image]
  --rootfs-realization HOW      assembled (no rootfs backing) or served (a rootfs backing over the
                                published chain); remote forces served  [assembled]
  --store-image IMAGE           the store's container image, already on the host (never pulled)
                                                                        [rustfs/rustfs:latest]
  --slow-mbit N                 the store's egress while a fill runs, in Mbit/s [16]
USAGE
}

for argument in "$@"; do
  case "${argument}" in -h | --help) usage; exit 0 ;; esac
done

# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh || { echo "scripts/acceptance-lib.sh does not load" >&2; exit 2; }
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh || { echo "scripts/acceptance-env.sh does not load" >&2; exit 2; }

bad_usage() { usage >&2; exit 2; }
value_follows() { (( $1 >= 2 )) || bad_usage; }

image="" mount_dir="" size="16G" port_base="" report_dir="" build=1
firecracker="${AGENTRUN_FIRECRACKER:-}" kernel="${AGENTRUN_KERNEL:-}" tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}" probe_v4="${AGENTRUN_PROBE_V4:-}" probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
memory_backend="device" rootfs_source="image" realization="assembled"
store_image="rustfs/rustfs:latest" slow_mbit=16

while (( $# )); do
  case "$1" in
    --image) value_follows $#; image="$2"; shift 2 ;;
    --mount) value_follows $#; mount_dir="$2"; shift 2 ;;
    --firecracker) value_follows $#; firecracker="$2"; shift 2 ;;
    --kernel) value_follows $#; kernel="$2"; shift 2 ;;
    --tools) value_follows $#; tools="$2"; shift 2 ;;
    --rootfs) value_follows $#; rootfs="$2"; shift 2 ;;
    --probe-v4) value_follows $#; probe_v4="$2"; shift 2 ;;
    --probe-v6) value_follows $#; probe_v6="$2"; shift 2 ;;
    --dns-resolver) value_follows $#; dns_resolver="$2"; shift 2 ;;
    --size) value_follows $#; size="$2"; shift 2 ;;
    --port-base) value_follows $#; port_base="$2"; shift 2 ;;
    --report-dir) value_follows $#; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    --memory-backend) value_follows $#; memory_backend="$2"; shift 2 ;;
    --rootfs-source) value_follows $#; rootfs_source="$2"; shift 2 ;;
    --rootfs-realization) value_follows $#; realization="$2"; shift 2 ;;
    --store-image) value_follows $#; store_image="$2"; shift 2 ;;
    --slow-mbit) value_follows $#; slow_mbit="$2"; shift 2 ;;
    *) bad_usage ;;
  esac
done

# A restore pages its memory through a device; no other backend is offered.
[[ ${memory_backend} == device ]] || bad_usage
case "${rootfs_source}" in image | remote) ;; *) bad_usage ;; esac
case "${realization}" in assembled | served) ;; *) bad_usage ;; esac
[[ ${slow_mbit} =~ ^[1-9][0-9]*$ ]] || bad_usage
[[ -n ${store_image} ]] || bad_usage

acc_slot_claim 1
port_base="${port_base:-$(acc_slot_port 2703)}"
for required in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n ${required} ]] || bad_usage
done
[[ ${port_base} =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 3 < 65536 )) || bad_usage
# Guests are restored over memory backings, whose listeners are the deepest sockets the node
# binds: a unix socket path holds 107 bytes.
if (( ${#mount_dir} > 37 )); then
  echo "--mount ${mount_dir}: at most 37 bytes" >&2
  bad_usage
fi
acc_args_checked

# On a remote rootfs every guest boots from a device, so the restored disk is served.
[[ ${rootfs_source} == remote ]] && realization="served"
served_disk=0
[[ ${realization} == served ]] && served_disk=1
# On a remote rootfs the disk's pattern is what the published chain's cut layer carries, and the
# fill of that layer has to still be running when the remote process stops.
disk_pattern_mib=16
(( served_disk )) && disk_pattern_mib=48

report_dir="${report_dir:-$(mktemp -d /tmp/hydration-acceptance.XXXXXX)}"
acc_report_init "${report_dir}"

node_port="${port_base}"
ingress_port=$((port_base + 1))
store_port=$((port_base + 3))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
node_toml="${config_dir}/node.toml"
data="${mount_dir}/node"
artifacts="${mount_dir}/artifacts"
hydrated="${mount_dir}/hydrated"
run_dir="${mount_dir}/run"
ops="${report_dir}/operations"
cli_log="${report_dir}/cli.log"
node_log="${report_dir}/node.log"
remote_log="${report_dir}/remote.log"
node_log_filter="${ACC_NODE_LOG:-agentrun=info,agentrun_node::entry::flat_build=debug,agentrun_node::subsystems::local=debug,warn}"
id_pattern='ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}'
store_name="agentrun-acceptance-store-${port_base}"
store_started=0 store_paused=0
access_key="" secret_key=""
fill_seen=0

acc_require_host curl jq openssl python3 fuser ss mount fallocate docker nsenter tc
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
# The drill never pulls: the store's image must already be on the host.
docker image inspect "${store_image}" > /dev/null 2>&1 \
  || acc_die "the store image ${store_image} is not on this host; the drill never pulls one"
if docker container inspect "${store_name}" > /dev/null 2>&1; then
  acc_die "a container named ${store_name} already exists; this run did not make it and will not remove it"
fi
for port in "${node_port}" "${ingress_port}" "$((port_base + 2))" "${store_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log")"
fi

# ---------------------------------------------------------------------------------------------
# Talking to the node.

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
# The node's control routes, as the control credential. The CLI has none of them.
control() { # <method> <path> [JSON body]
  curl -sS --fail-with-body --max-time 900 -X "$1" \
    -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
sandbox_id() { grep -oE "${id_pattern}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${cli_log}" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
# The tenant's verbs as this drill names them. `create <template> --boot --mem-mib N` boots and
# never takes warm stock (this node requires vCPUs beside memory). Prints the new sandbox's ID.
create() { # <template> [--boot --mem-mib N]
  local template="$1" out
  shift
  if [[ ${1:-} == --boot ]]; then
    out=$(tenant create --template "${template}" --warm never --vcpus 2 --mem-mib "$3" 2>&1)
  else
    out=$(tenant create --template "${template}" --startup 2>&1)
  fi
  printf '%s\n' "${out}" >> "${cli_log}"
  printf '%s\n' "${out}" | sandbox_id
}
kill_sandbox() { # <sandbox>
  [[ -n ${1:-} ]] || return 0
  tenant delete "$1" >> "${cli_log}" 2>&1 || acc_note "the delete of $1 answered an error (see cli.log)"
}
# A node that restarted refuses a sandbox it is still settling with a retryable answer, even once
# an operation that ran through the restart reads as sealed; the CLI exits 75 for it.
tenant_settled() { # <sandbox verb arguments...>
  local i status=0
  for ((i = 0; i < 30; i++)); do
    tenant "$@" >> "${cli_log}" 2>&1
    status=$?
    (( status == 75 )) || return "${status}"
    sleep 1
  done
  return "${status}"
}
guest() { # <sandbox> <shell script>: runs the script in the guest; its output on stdout
  local sandbox="$1" script="$2" i status=0
  for ((i = 0; i < 30; i++)); do
    tenant exec "${sandbox}" -- sh -c "${script}" 2>> "${cli_log}"
    status=$?
    (( status == 75 )) || return "${status}"
    sleep 1
  done
  return "${status}"
}

# ---------------------------------------------------------------------------------------------
# Reading the node: metrics, records, logs.

node_metric() { # <family>: one unlabelled family of the control process's metrics
  curl -sS --max-time 10 -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    "${endpoint}/metrics" 2>/dev/null | awk -v name="$1" '$1 == name { printf "%.0f\n", $2; exit }'
}
remote_metric() { # <family>: one unlabelled family of the remote process's own listener
  curl -sS --max-time 10 "$(acc_metrics_url "${node_toml}" remote)/metrics" 2>/dev/null \
    | awk -v name="$1" '$1 == name { printf "%.0f\n", $2; exit }'
}
record_dirs() { # <kind>: how many record directories of that kind the data directory holds
  local count=0 dir
  for dir in "${data}/$1"/*/; do [[ -d ${dir} ]] && count=$((count + 1)); done
  echo "${count}"
}
# The remote process has one gauge of memory and disk backings together: one kind is the gauge
# less the record directories of the other.
memory_backings() {
  local total
  total=$(remote_metric agentrun_remote_backings)
  [[ -n ${total} ]] || return 1
  echo $((total - $(record_dirs root-backings)))
}
disk_backings() {
  local total
  total=$(remote_metric agentrun_remote_backings)
  [[ -n ${total} ]] || return 1
  echo $((total - $(record_dirs memory-backings)))
}
sandbox_backings() { # <sandbox>: the memory backings recorded for the sandbox
  local count=0 dir
  for dir in "${data}/memory-backings/$1"-*/; do [[ -d ${dir} ]] && count=$((count + 1)); done
  echo "${count}"
}
pager_pid() { # <sandbox>: the remote process serving the sandbox's memory
  local owner
  for owner in "${data}/memory-backings/$1"-*/pager.owner.json; do
    [[ -f ${owner} ]] && { jq -r '.pid // empty' "${owner}"; return 0; }
  done
  return 1
}
disk_pid() { # <sandbox>: the remote process serving the sandbox's disk
  local owner
  for owner in "${data}/root-backings/$1"-*/owner.json; do
    [[ -f ${owner} ]] && { jq -r '.pid // empty' "${owner}"; return 0; }
  done
  return 1
}
vmm_pid() { # <sandbox>: the VMM whose owner manifest names the sandbox
  local owner
  for owner in "${data}"/vms/*/owner.json; do
    [[ -f ${owner} ]] || continue
    if [[ $(jq -r '.owner_lease.sandbox_id // empty' "${owner}" 2>/dev/null) == "$1" ]]; then
      jq -r '.pid' "${owner}"
      return 0
    fi
  done
  return 1
}
log_count() { # <log> <extended regular expression>
  acc_log_plain "$1" | grep -cE -- "$2" || true
}
keeper_ends() { log_count "${node_log}" "a keeper ended a run|a backing was lost; its run ends"; }
# The node links the memory image of a checkpoint it made as a flat image of its chain, and a
# chain it holds as a flat image makes no memory fill: its objects are redundant there. It finds
# an image file gone at its next offer of it, which is then a miss.
lose_flat_images() { # <step>: deletes the image file of every flat memory image; the entries stay
  local entry dir name lost=0
  for entry in "${data}"/flat-memory/*/entry.json; do
    [[ -f ${entry} ]] || continue
    dir=$(dirname "${entry}")
    name=$(jq -r '.image // empty' "${entry}" 2>/dev/null)
    [[ -n ${name} && -f ${dir}/${name} ]] || continue
    rm -f "${dir:?}/${name:?}"
    lost=$((lost + 1))
  done
  acc_note "$1: ${lost} flat memory image(s) the node linked from its own checkpoint are deleted"
}
await_value() { # <description> <expected> <seconds> <command...>: polls each second until it prints the value
  local description="$1" expected="$2" seconds="$3" got="" deadline
  shift 3
  deadline=$((SECONDS + seconds))
  while :; do
    got=$("$@")
    [[ ${got} == "${expected}" ]] && break
    (( SECONDS < deadline )) || break
    sleep 1
  done
  acc_expect "${description}" "${expected}" "${got}"
  [[ ${got} == "${expected}" ]]
}

# ---------------------------------------------------------------------------------------------
# The pattern: a 320 MiB tmpfs holding 256 MiB of random bytes, and a disk pattern.

pattern_script="mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=320m tmpfs /mnt/mem) && dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=256 2>/dev/null && dd if=/dev/urandom of=/root/pattern bs=1M count=${disk_pattern_mib} 2>/dev/null && sync"
sums() { # <sandbox>: the sums of the whole of both patterns, as two words
  guest "$1" 'md5sum /mnt/mem/pattern /root/pattern' | awk '{ print $1 }' | xargs
}
# The disk read past the guest's page cache, so it reaches the device and whatever serves it.
disk_sum() { # <sandbox>
  guest "$1" 'sync && echo 3 > /proc/sys/vm/drop_caches && md5sum /root/pattern' | awk '{ print $1; exit }'
}
# An empty expectation is a step that never ran, not a match.
expect_sums() { # <description> <expected sums> <sandbox>
  local description="$1" expected="$2" actual
  if [[ $(wc -w <<< "${expected}") -ne 2 ]]; then
    acc_fail "${description}: no expectation to compare with (the step that takes it never ran)"
    return 1
  fi
  actual=$(sums "$3")
  acc_expect "${description}" "${expected}" "${actual}"
  [[ ${actual} == "${expected}" ]]
}
expect_disk() { # <description> <sandbox>: the disk pattern, read past the page cache
  local expected
  expected=$(awk '{ print $2 }' <<< "${first_sums}")
  if [[ -z ${expected} ]]; then
    acc_fail "$1: no expectation of the disk pattern (the step that takes it never ran)"
    return 1
  fi
  acc_expect "$1" "${expected}" "$(disk_sum "$2")"
}

# The guest's writable drive offers discard and the disk under it takes it. An overlay root's `/`
# is the overlay, which takes no trim: its writable disk is mounted at /run/agentrun-storage/root.
# The file freed is at most 32 MiB and half of what the disk has free, and it is removed however
# the write ends, so a failure costs no later step its room.
trim_script=$(cat <<'SH'
root=/
grep -q ' /run/agentrun-storage/root ' /proc/mounts && root=/run/agentrun-storage/root
free=$(df -Pk "$root" | awk 'NR == 2 { print $4 }')
mib=$((free / 2048))
[ "$mib" -gt 32 ] && mib=32
file="$root/.acceptance-trim"
trap 'rm -f "$file"' EXIT
dd if=/dev/urandom of="$file" bs=1M count="$mib" 2>/dev/null
sync
rm -f "$file"
sync
fstrim -v "$root"
SH
)

# ---------------------------------------------------------------------------------------------
# The node-control vocabulary: pause, publish, release, restore.

operation_digest() { # <verb> <operation>
  printf 'sha256:%s' "$(printf '%s:%s' "$1" "$2" | sha256sum | cut -d' ' -f1)"
}
mutation() { # <operation> <verb>
  jq -nc --arg request "$(acc_uuid_v7)" --arg operation "$1" \
    --arg digest "$(operation_digest "$2" "$1")" \
    '{request_id: $request, operation_id: $operation, operation_digest: $digest, tenant_id: "accept01"}'
}
# The drill publishes the checkpoint itself, under the artifact the node derives from the
# sandbox, the tenancy and this pause: the pause keeps it on the node.
pause_body() { # <operation>
  jq -nc --argjson mutation "$(mutation "$1" pause)" \
    '{mutation: $mutation, kind: "memory", retention: "node_local"}'
}
# A restore on the same node keeps the sealed sandbox's tenant and node tag and takes a fresh id
# segment: a uuid7's 128 bits as 25 fixed-width base36 digits.
new_sandbox_id() { # <sealed sandbox>
  python3 - "$1" "$(acc_uuid_v7)" <<'PY'
import sys

old, uuid = sys.argv[1], sys.argv[2]
prefix, tenant, _, node = old.split("-")
n = int(uuid, 16)
digits = "0123456789abcdefghijklmnopqrstuvwxyz"
segment = "".join(digits[n // 36**i % 36] for i in reversed(range(25)))
print("-".join([prefix, tenant, segment, node]))
PY
}
await_phase() { # <operation> <phase> <out file>: the operation's disposition once it reads the phase
  local operation="$1" phase="$2" out="$3" i now=""
  for ((i = 0; i < 480; i++)); do
    if control GET "/internal/v1/operations/${operation}/disposition" > "${out}.part" 2>> "${cli_log}"; then
      now=$(jq -r '.phase // empty' "${out}.part" 2>/dev/null)
      if [[ ${now} == "${phase}" ]]; then
        mv "${out}.part" "${out}"
        return 0
      fi
      if [[ ${now} == failed ]]; then
        mv "${out}.part" "${out}"
        acc_fail "operation ${operation} failed: $(jq -c '.error' "${out}" 2>/dev/null)"
        return 1
      fi
    fi
    sleep 0.5
  done
  acc_fail "operation ${operation} did not read ${phase} within 240 s (last: ${now:-no answer})"
  return 1
}
pause_sealed() { # <label> <sandbox>: a memory pause kept on the node, its disposition in the label's record
  local label="$1" sandbox="$2" operation
  operation=$(acc_uuid_v7)
  printf '%s\n' "${operation}" > "${ops}/${label}.operation"
  printf '%s\n' "${sandbox}" > "${ops}/${label}.sandbox"
  if ! control POST "/internal/v1/sandboxes/${sandbox}:pause" "$(pause_body "${operation}")" \
    >> "${cli_log}" 2>&1; then
    acc_fail "${label}: the pause of ${sandbox} was refused (see cli.log)"
    return 1
  fi
  echo >> "${cli_log}"
  await_phase "${operation}" applied "${ops}/${label}.sealed.json" || return 1
  acc_pass "${label}: ${sandbox} paused, its checkpoint sealed"
}
publish() { # <label>: the label's checkpoint, published to the store
  local label="$1" artifact operation body i phase=""
  artifact=$(jq -r '.pause_sealed.artifact.artifact_id // empty' "${ops}/${label}.sealed.json" 2>/dev/null)
  operation=$(cat "${ops}/${label}.operation" 2>/dev/null)
  if [[ -z ${artifact} || -z ${operation} ]]; then
    acc_fail "${label}: no sealed artifact to publish"
    return 1
  fi
  body=$(jq -nc --arg operation "${operation}" '{operation_id: $operation, fence: 1}')
  for ((i = 0; i < 600; i++)); do
    if control PUT "/internal/v1/artifacts/${artifact}/publication" "${body}" \
      > "${ops}/${label}.publication.part" 2>> "${cli_log}"; then
      phase=$(jq -r '.phase // empty' "${ops}/${label}.publication.part" 2>/dev/null)
      case "${phase}" in
        published)
          mv "${ops}/${label}.publication.part" "${ops}/${label}.published.json"
          acc_pass "${label}: published (${artifact})"
          return 0
          ;;
        failed | cancelled)
          mv "${ops}/${label}.publication.part" "${ops}/${label}.published.json"
          acc_fail "${label}: the publication ended ${phase}: $(jq -c '.failure' "${ops}/${label}.published.json")"
          return 1
          ;;
      esac
      # A blocked step waits for an operator: nothing this drill does will move it.
      if [[ $(jq -r '.failure.class // empty' "${ops}/${label}.publication.part" 2>/dev/null) == blocked ]]; then
        acc_fail "${label}: the publication is blocked while ${phase}: $(jq -r '.failure.reason' "${ops}/${label}.publication.part")"
        return 1
      fi
    fi
    sleep 1
  done
  acc_fail "${label}: not published within 600 s (last phase: ${phase:-no answer})"
  return 1
}
# The node forgets its own copy, so what follows reads only what a node that never saw the
# checkpoint could.
release() { # <label>
  local artifact answer
  artifact=$(jq -r '.pause_sealed.artifact.artifact_id // empty' "${ops}/$1.sealed.json" 2>/dev/null)
  answer=$(control POST "/internal/v1/artifacts/${artifact}:release" '{"tenant_id": "accept01"}' 2>> "${cli_log}")
  printf '%s\n' "${answer}" >> "${cli_log}"
  acc_expect "$1: the node releases its own copy" "true" "$(jq -r '.dropped' <<< "${answer}" 2>/dev/null)"
}
# The node answers a restore once the sandbox runs and keeps no disposition of it: the answer is
# the outcome, an error is its body. The tenant archives where the checkpoint was published, so
# the node never deletes the restored sandbox's checkpoints to free disk. Times are Unix ms.
restore() { # <label>: prints the new sandbox's ID
  local label="$1" sealed="${ops}/$1.sealed.json" published="${ops}/$1.published.json"
  local old new operation body status answer rootfs
  rootfs=$(jq -nc --arg how "${realization}" '[$how]')
  old=$(jq -r '.sandbox.sandbox_id // empty' "${sealed}" 2>/dev/null)
  if [[ -z ${old} || ! -s ${published} ]]; then
    acc_fail "${label}: no sealed sandbox or publication to restore"
    return 1
  fi
  new=$(new_sandbox_id "${old}")
  operation=$(acc_uuid_v7)
  body=$(jq -nc --slurpfile sealed "${sealed}" --slurpfile published "${published}" \
    --arg request "$(acc_uuid_v7)" --arg operation "${operation}" \
    --arg digest "$(operation_digest restore "${operation}")" --arg execution "$(acc_uuid_v7)" \
    --argjson now "$(acc_now_ms)" --argjson rootfs "${rootfs}" '
    $sealed[0] as $s | $published[0] as $p | $s.sandbox as $r | $s.pause_sealed.artifact as $a |
    {request_id: $request, operation_id: $operation, operation_digest: $digest,
     tenant_id: $r.tenant_id, tenancy: "1", instance_uid: $r.owner.instance_uid,
     execution_id: $execution, resume_mode: "memory_restore",
     source: {kind: "ready", sealed: null, committed: null,
       ready: {artifact_id: $a.artifact_id, kind: "snapshot", manifest_digest: $p.manifest_digest,
               tenant_id: $a.tenant_id, compatibility_fingerprint: $a.compatibility_fingerprint,
               cpu_template: $a.cpu_template, restore_format: $a.restore_format,
               agent_wire: $a.agent_wire, memory_base: ($a.memory_base // null),
               boot_fingerprint: $a.boot_fingerprint,
               vcpus: $r.resources.vcpus, mem_mib: $r.resources.mem_mib,
               disk_mib: $r.resources.disk_mib, ready_revision: 1,
               object_url: $p.durable_location, object_access_expires_at: ($now + 3600000),
               memory_chain: $p.memory_chain, rootfs_chain: $p.rootfs_chain}},
     restore_spec: ($r | {template_ref, backend, cpu_template, resources, class, limits, labels,
                          effective_lifecycle, effective_network, created_at}),
     remote_memory: ["device"],
     rootfs: $rootfs,
     lease_expires_at: ($now + 3600000), expires_at: $r.expires_at,
     network_authority: {mandatory_epoch: ($r.effective_network.policy.mandatory_epoch // 0)},
     archive_target: "object_storage"}') || { acc_fail "${label}: the restore request cannot be built"; return 1; }
  answer="${ops}/${label}.restore.${new}.json"
  printf '%s\n' "${body}" > "${ops}/${label}.restore.${new}.request.json"
  status=$(curl -sS -o "${answer}" -w '%{http_code}' --max-time 900 -X POST \
    -H "Authorization: Bearer $(cat "${secrets}/control-token")" -H "content-type: application/json" \
    --data "${body}" "${endpoint}/internal/v1/sandboxes/${new}:restore" 2>> "${cli_log}")
  printf 'restore of %s as %s (rootfs %s): %s %s\n' "${label}" "${new}" "${rootfs}" "${status}" \
    "$(head -c 2000 "${answer}" 2>/dev/null)" >> "${cli_log}"
  if [[ ${status} != 200 ]]; then
    acc_fail "${label}: the restore was refused (${status}): $(head -c 400 "${answer}" 2>/dev/null)"
    return 1
  fi
  printf '%s\n' "${new}"
}

# ---------------------------------------------------------------------------------------------
# The node's processes.

start_node() {
  acc_start_node node "${node_log}" env "RUST_LOG=${node_log_filter}" "${bin}/agentrund" --config "${node_toml}"
  acc_wait_port "${node_port}" node 240 \
    || acc_die "the control process does not listen: $(tail -n 3 "${node_log}")"
  acc_wait_ready "${node_port}" node 240 \
    || acc_die "the control process does not serve: $(tail -n 3 "${node_log}")"
}
# A replacement is started only once the process it replaces is gone: a second remote process
# beside a live one would contend for the same backings.
start_remote() {
  local running i
  # The record holds the pid and its start time: the library reads it, and a pid another
  # process took since reads as none.
  running=$(_acc_pid_of node-remote 2>/dev/null)
  for ((i = 0; i < 40; i++)); do
    [[ -n ${running} ]] && kill -0 "${running}" 2>/dev/null || break
    sleep 0.25
  done
  if [[ -n ${running} ]] && kill -0 "${running}" 2>/dev/null; then
    acc_fail "the remote process ${running} still runs; no replacement is started beside it"
    return 1
  fi
  acc_start_remote node "${remote_log}" "${bin}/agentrund" "${node_toml}"
  if ! acc_wait_remote "${run_dir}" node-remote 120; then
    acc_fail "the remote process does not serve: $(tail -n 3 "${remote_log}")"
    return 1
  fi
}
remote_pid() { # the running remote process
  local pid
  pid=$(_acc_pid_of node-remote 2>/dev/null)
  [[ -n ${pid} ]] || pid=$(pager_pid "${restored}")
  echo "${pid}"
}
await_replacement() { # <sandbox> <old pid>: a different live remote process serves its memory
  local sandbox="$1" old="$2" pid="" deadline=$((SECONDS + 60))
  while (( SECONDS < deadline )); do
    pid=$(pager_pid "${sandbox}")
    if [[ -n ${pid} && ${pid} != "${old}" ]] && kill -0 "${pid}" 2>/dev/null; then
      acc_pass "a replacement (${pid}) serves the memory of ${sandbox}, not ${old}"
      return 0
    fi
    sleep 1
  done
  acc_fail "no other live remote process serves the memory of ${sandbox} (it names ${pid:-none})"
  return 1
}

# ---------------------------------------------------------------------------------------------
# The store: an S3-compatible origin in a container, its data directory on the scratch (made as
# root, which is why it runs as root inside the container).

store_pid() { docker inspect -f '{{.State.Pid}}' "${store_name}" 2>/dev/null; }
# The bucket, by a request signed here, so that no S3 client needs installing: the drill runs on a
# host with nothing but python3. A bucket already there answers 409, which is success.
create_bucket() {
  STORE_ACCESS_KEY="${access_key}" STORE_SECRET_KEY="${secret_key}" \
    python3 - "http://127.0.0.1:${store_port}" hydration <<'PY'
import datetime, hashlib, hmac, os, sys, time, urllib.error, urllib.request

endpoint, bucket = sys.argv[1], sys.argv[2]
access, secret = os.environ["STORE_ACCESS_KEY"], os.environ["STORE_SECRET_KEY"]
host = endpoint.split("://", 1)[1]
region = "us-east-1"

def mac(key, text):
    return hmac.new(key, text.encode(), hashlib.sha256).digest()

for attempt in range(60):
    now = datetime.datetime.now(datetime.timezone.utc)
    stamp, day = now.strftime("%Y%m%dT%H%M%SZ"), now.strftime("%Y%m%d")
    payload = hashlib.sha256(b"").hexdigest()
    signed = "host;x-amz-content-sha256;x-amz-date"
    canonical = "\n".join(["PUT", "/" + bucket, "", "host:" + host,
                           "x-amz-content-sha256:" + payload, "x-amz-date:" + stamp, "",
                           signed, payload])
    scope = "%s/%s/s3/aws4_request" % (day, region)
    to_sign = "\n".join(["AWS4-HMAC-SHA256", stamp, scope,
                         hashlib.sha256(canonical.encode()).hexdigest()])
    key = mac(mac(mac(mac(("AWS4" + secret).encode(), day), region), "s3"), "aws4_request")
    signature = hmac.new(key, to_sign.encode(), hashlib.sha256).hexdigest()
    request = urllib.request.Request(endpoint + "/" + bucket, data=b"", method="PUT", headers={
        "x-amz-content-sha256": payload,
        "x-amz-date": stamp,
        "Authorization": "AWS4-HMAC-SHA256 Credential=%s/%s, SignedHeaders=%s, Signature=%s"
        % (access, scope, signed, signature),
    })
    try:
        with urllib.request.urlopen(request, timeout=5) as answer:
            status = answer.status
    except urllib.error.HTTPError as error:
        status = error.code
    except OSError:
        status = None
    if status in (200, 409):
        sys.exit(0)
    time.sleep(1)
sys.exit(1)
PY
}
start_store() {
  local env_file="${secrets}/store.env"
  access_key=$(head -c 15 /dev/urandom | od -An -tx1 | tr -d ' \n')
  secret_key=$(head -c 30 /dev/urandom | od -An -tx1 | tr -d ' \n')
  mkdir -p "${mount_dir}/store"
  (umask 077 && printf 'RUSTFS_ACCESS_KEY=%s\nRUSTFS_SECRET_KEY=%s\nRUSTFS_VOLUMES=/data\nRUSTFS_ADDRESS=0.0.0.0:9000\n' \
    "${access_key}" "${secret_key}" > "${env_file}")
  if ! docker run -d --name "${store_name}" --user 0:0 -p "127.0.0.1:${store_port}:9000" \
    --env-file "${env_file}" -v "${mount_dir}/store:/data" "${store_image}" \
    > "${report_dir}/store.id" 2>&1; then
    acc_die "the store does not start: $(tail -n 3 "${report_dir}/store.id")"
  fi
  store_started=1
  create_bucket || acc_die "the store does not create its bucket within 60 s"
  acc_note "the store ${store_name} serves 127.0.0.1:${store_port} with the bucket hydration"
}
# The fill reads the store's responses, so the store's own egress is shaped from inside its
# network namespace.
shape_store() {
  if nsenter -t "$(store_pid)" -n tc qdisc replace dev eth0 root tbf rate "${slow_mbit}mbit" \
    burst 64kb latency 400ms >> "${cli_log}" 2>&1; then
    acc_pass "the store's egress is slowed to ${slow_mbit} Mbit/s"
  else
    acc_fail "the store's egress cannot be shaped"
  fi
}
unshape_store() {
  nsenter -t "$(store_pid)" -n tc qdisc del dev eth0 root >> "${cli_log}" 2>&1 \
    || acc_note "the store's egress had no shaping to remove"
}
stop_store() {
  (( store_started )) || return 0
  (( store_paused )) && docker unpause "${store_name}" > /dev/null 2>&1
  docker logs "${store_name}" > "${report_dir}/store.log" 2>&1
  docker rm -f "${store_name}" > /dev/null 2>&1 || acc_fail "the store's container ${store_name} cannot be removed"
  store_started=0
}

# ---------------------------------------------------------------------------------------------
# The node file: the shipped example, edited key by key.

write_node_file() {
  local f="${node_toml}" serve_held=false
  [[ ${rootfs_source} == remote ]] && serve_held=true
  cp deploy/agentrund.example.toml "${f}"
  acc_node_dirs "${f}" "${data}"
  acc_toml_set "${f}" node run_dir "\"${run_dir}\""
  acc_toml_set "${f}" api listen "\"127.0.0.1:${node_port}\""
  acc_toml_set "${f}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
  acc_toml_set "${f}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
  acc_toml_set "${f}" vmm tools_drive "\"$(readlink -f "${tools}")\""
  acc_toml_set "${f}" artifact_storage root "\"${artifacts}\""
  # The example's template names a root this node lacks.
  acc_toml_drop "${f}" template.artifacts
  acc_toml_set "${f}" network deny_always_file "\"${config_dir}/deny.always\""
  acc_toml_set "${f}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
  acc_toml_set "${f}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
  acc_toml_set "${f}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
  acc_toml_set "${f}" network.native dns_resolver "\"${dns_resolver}\""
  acc_native_plane "${f}"
  acc_slot_node "${f}" node1
  acc_toml_set "${f}" network.probes ipv4_endpoint "\"${probe_v4}\""
  acc_toml_set "${f}" network.probes ipv6_endpoint "\"${probe_v6}\""
  acc_toml_set "${f}" auth admin_token_file "\"${secrets}/admin-token\""
  acc_toml_set "${f}" auth control_token_file "\"${secrets}/control-token\""
  acc_ticket_keys "${f}" "${secrets}"
  acc_toml_drop "${f}" auth.tenants
  # A scratch node on loopback: cleartext listeners, and every directory and file it writes or
  # reads on the scratch filesystem rather than the production host's.
  acc_toml_set "${f}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_set "${f}" api transport '"loopback-cleartext"'
  acc_toml_drop "${f}" tls
  acc_toml_set "${f}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${f}" network.ingress.tls
  acc_toml_set "${f}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${f}" network.audit file "\"${run_dir}/net/egress-audit.jsonl\""
  acc_toml_set "${f}" remote_block sparse_cache_dir "\"${data}/sparse-chunks\""
  acc_toml_set "${f}" remote_block.range_provider enabled false
  acc_toml_drop "${f}" capacity.disk.volumes
  acc_toml_set "${f}" capacity.disk node_reserve_mib 0
  # The origin is the store, and fills land in the hydration store.
  acc_toml_drop "${f}" artifact_storage.origin
  acc_toml_set "${f}" hydration dirs "[\"${hydrated}\"]"
  acc_toml_set "${f}" remote_block serve_held_images "${serve_held}"
  cat >> "${f}" <<EOF

[[auth.tenants]]
name = "accept01"
token_file = "${secrets}/tenant-token"

[artifact_storage.origin]
kind = "s3"
id = "accept"
endpoint = "http://127.0.0.1:${store_port}"
region = "us-east-1"
bucket = "hydration"
prefix = ""
addressing = "path"
credentials = { kind = "static", access_key_id = "${access_key}", secret_access_key = "${secret_key}" }
EOF
  # The template is the image as an overlay root, whose objects sit in a directory every node of
  # a cell would read the template from: the node reads them beside the manifest as the root's
  # complete-local origin, so no origin of its own is named for them.
  acc_overlay_template "${f}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}"
}

# ---------------------------------------------------------------------------------------------
# Teardown: the order is the contract.

teardown() {
  local unported
  acc_stop_checked node
  # The guests first, then what served their memory: a device closed under a VM that still maps
  # it waits for the mapping.
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${run_dir}"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  # The store's data directory is on the scratch: its container goes before the scratch does.
  stop_store
  [[ -d ${config_dir} ]] && cp -r "${config_dir}" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${node_log}"
  acc_native_net_destroy "${node_log}"
  unported=$(acc_unported_list)
  [[ -n ${unported} ]] && acc_note "not yet ported: ${unported}"
  if (( ${ACC_FAILURES:-0} > 0 )); then
    acc_note "RESULT ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT hydration acceptance passed; report in ${report_dir}"
  exit 0
}

# ---------------------------------------------------------------------------------------------
# The steps, run top to bottom: a failed check fails the run and the steps after it still run. A
# step returns non-zero only when it ends early; the run dies only where what follows has nothing
# to read (no published checkpoint, no restored guest).

booted="" restored="" first_sums=""

step_1() {
  acc_note "step 1: a checkpoint published to object storage (rootfs ${rootfs_source}, ${realization})"
  local trimmed bytes digest
  booted=$(create acceptance --boot --mem-mib 1024)
  if [[ -z ${booted} ]]; then
    acc_fail "step 1: the guest is not created (see cli.log)"
    return 1
  fi
  acc_pass "step 1: ${booted} runs"
  succeeds "step 1: 256 MiB of memory and ${disk_pattern_mib} MiB of disk written" guest "${booted}" "${pattern_script}"
  first_sums=$(sums "${booted}")
  acc_note "step 1: the guest reads ${first_sums}"
  trimmed=$(guest "${booted}" "${trim_script}")
  printf '%s\n' "${trimmed}" >> "${cli_log}"
  bytes=$(grep -oE '[0-9]+ bytes' <<< "${trimmed}" | head -n 1 | cut -d' ' -f1)
  if (( ${bytes:-0} > 0 )); then
    acc_pass "step 1: the guest's disk takes a trim (${bytes} bytes)"
  else
    acc_fail "step 1: the guest's disk takes no trim: ${trimmed:-no answer}"
  fi
  pause_sealed first "${booted}" || return 1
  publish first || return 1
  release first
  # What follows reads only what a node that never saw this checkpoint could.
  find "${artifacts}/published/objects" -mindepth 1 -maxdepth 1 -exec rm -rf {} + 2>/dev/null
  acc_note "step 1: every object this node wrote under the published objects is deleted"
  lose_flat_images "step 1"
  # Whichever the template is, the disk leaves the node as a chain.
  digest=$(jq -r '.rootfs_chain.document_digest // empty' "${ops}/first.published.json")
  if [[ ${digest} == sha256:* ]]; then
    acc_pass "step 1: the publication names the disk's chain (${digest})"
  else
    acc_fail "step 1: the publication names no disk chain (${digest:-none})"
  fi
  if [[ ${rootfs_source} == remote ]]; then
    if [[ -d ${mount_dir}/checkpoints ]]; then
      find "${mount_dir}/checkpoints" -mindepth 1 -maxdepth 1 -exec rm -rf {} + 2>/dev/null
      acc_note "step 1: the cut layers under ${mount_dir}/checkpoints are deleted"
    else
      acc_note "step 1: no cut layers under ${mount_dir}/checkpoints to delete"
    fi
  fi
}

# A fill runs in the remote process: a control-process restart leaves it running, and only a
# restart of the remote process stops one partway.
await_fill_start() {
  local deadline=$((SECONDS + 60)) fills
  while :; do
    fills=$(node_metric agentrun_hydration_fills)
    if (( ${fills:-0} > 0 )) || (( $(log_count "${node_log}" "a hydration fill ended") > 0 )); then
      fill_seen=1
      acc_pass "step 2: a fill started (${fills:-0} running)"
      return 0
    fi
    (( SECONDS < deadline )) || break
    sleep 1
  done
  acc_fail "step 2: no fill started within 60 s"
  return 1
}
# The fill can finish before the stop: what the guest read is in the node's sparse cache, and a
# device's read-ahead reads more of the chain than a pager's faults do. Finished means no partial
# file under the staging directory and a whole file over 1 MiB outside it: the chain's page data
# is the one object larger than a bitmap.
filled_at_stop() {
  local staging="${hydrated}/.staging"
  [[ -z $(find "${staging}" -type f -print -quit 2>/dev/null) ]] \
    && [[ -n $(find "${hydrated}" -path "${staging}" -prune -o -type f -size +1M -print -quit 2>/dev/null) ]]
}

step_2() {
  acc_note "step 2: restored paged from object storage, and filled across a remote-process restart"
  local finished=0 staged
  restored=$(restore first) || return 1
  acc_pass "step 2: the publication runs as ${restored}"
  await_value "step 2: one memory backing serves it" 1 10 memory_backings
  acc_expect "step 2: rootfs backings" "${served_disk}" "$(disk_backings)"
  expect_sums "step 2: the pattern reads back from the store" "${first_sums}" "${restored}"
  shape_store
  await_fill_start
  sleep 8
  filled_at_stop && finished=1
  acc_stop_checked node-remote
  if (( finished )); then
    acc_note "step 2: the fill had already finished when the remote process stopped (a device's read-ahead reads more of the chain than a pager's faults)"
  else
    staged=$(find "${hydrated}/.staging" -type f -print -quit 2>/dev/null)
    if [[ -n ${staged} ]]; then
      acc_pass "step 2: the staging directory holds what the stopped fill assembled (${staged##*/})"
    else
      acc_fail "step 2: the stopped fill left nothing under the staging directory"
    fi
  fi
  start_remote || return 1
  expect_sums "step 2: the guest still reads the pattern through the replacement" "${first_sums}" "${restored}"
}

step_3() {
  (( served_disk )) || return 0
  acc_note "step 3: in the middle of the fill, its worker dies and its disk is cut"
  local worker
  worker=$(disk_pid "${restored}")
  if [[ -z ${worker} ]]; then
    acc_fail "step 3: no process serves the disk of ${restored}"
    return 1
  fi
  kill -KILL "${worker}"
  start_remote || return 1
  expect_disk "step 3: through the replaced worker the disk reads back past the page cache" "${restored}"
  # A pause cut the disk in the middle of the fill.
  pause_sealed cut "${restored}" || return 1
  succeeds "step 3: it resumes over the chain it cut" tenant_settled resume "${restored}"
  expect_sums "step 3: it reads back everything over the cut chain" "${first_sums}" "${restored}"
}

# Filled means nothing missing for longer than one pass of the node's hydration loop (every
# 5 s), and a fill has started: a reading taken right after a cut moved the guest onto a new chain
# can predate the pass that derives the new chain's job.
await_filled() {
  local deadline=$((SECONDS + 600)) zero_since="" missing fills
  while (( SECONDS < deadline )); do
    fills=$(node_metric agentrun_hydration_fills)
    (( ${fills:-0} > 0 )) && fill_seen=1
    (( $(log_count "${node_log}" "a hydration fill ended") > 0 )) && fill_seen=1
    missing=$(node_metric agentrun_hydration_missing_bytes)
    if [[ ${missing} == 0 ]] && (( fill_seen )); then
      [[ -n ${zero_since} ]] || zero_since=${SECONDS}
      if (( SECONDS - zero_since >= 7 )); then
        acc_pass "step 4: the chain is filled: nothing missing for $((SECONDS - zero_since)) s"
        return 0
      fi
    else
      zero_since=""
    fi
    sleep 1
  done
  acc_fail "step 4: the chain is not filled within 600 s (${missing:-unknown} bytes missing, a fill seen: ${fill_seen})"
  return 1
}

step_4() {
  acc_note "step 4: the chain is filled"
  local filled
  await_filled
  unshape_store
  if (( served_disk )); then
    filled=$(acc_log_plain "${node_log}" | grep -F "a hydration fill ended" | grep -F "key=rootfs-" \
      | grep -oE 'filled=[0-9]+' | cut -d= -f2 | awk '{ s += $1 } END { print s + 0 }')
    if (( filled >= 1 )); then
      acc_pass "step 4: the disk's chain was filled too (${filled} objects)"
    else
      acc_fail "step 4: no fill of the disk's chain filled an object"
    fi
  fi
  acc_unported "step 4: the next fills resumed the bytes the stopped ones had written" \
    "the remote process keeps what a stopped fill wrote and resumes from it, but reports the bytes it resumed nowhere"
}

step_5() {
  acc_note "step 5: its origin goes away"
  local fresh pager worker
  # A loaded host can miss the runtime's 10 s bound on freezing the store's cgroup: asked again,
  # the freeze that was under way has landed or lands.
  if docker pause "${store_name}" >> "${cli_log}" 2>&1 \
    || { sleep 2; docker pause "${store_name}" >> "${cli_log}" 2>&1; } \
    || [[ "$(docker inspect -f '{{.State.Paused}}' "${store_name}" 2>> "${cli_log}")" == true ]]; then
    store_paused=1
    acc_pass "step 5: the store is paused"
  else
    acc_fail "step 5: the store cannot be paused"
  fi
  # Pages the guest never touched since its restore: its backing can serve them only from the
  # node's hydration store.
  fresh=$(guest "${restored}" 'mkdir -p /mnt/fresh && (mountpoint -q /mnt/fresh || mount -t tmpfs -o size=224m tmpfs /mnt/fresh) && a=$(yes 0123456789abcdef | head -c 201326592 | tee /mnt/fresh/bulk | md5sum | cut -d" " -f1) && b=$(md5sum < /mnt/fresh/bulk | cut -d" " -f1) && echo "$a $b"')
  if [[ $(wc -w <<< "${fresh}") -eq 2 && $(awk '{ print ($1 == $2) }' <<< "${fresh}") == 1 ]]; then
    acc_pass "step 5: with no origin, 192 MiB of untouched memory is written and read back (${fresh%% *})"
  else
    acc_fail "step 5: with no origin, the untouched memory streamed and read back differ: ${fresh:-no answer}"
  fi
  # The node's line names how the restore mapped its memory: a filled part (or an image) with no
  # device, which no process serves, or a device a backing serves.
  local mapped
  mapped=$(acc_log_plain "${node_log}" | grep -F "a restore's memory is mapped" | grep -F "${restored}" \
    | tail -n 1 | grep -oE 'memory="?[a-z+-]+' | tail -n 1 | sed -E 's/^memory="?//')
  if [[ $(sandbox_backings "${restored}") == 0 ]]; then
    if [[ ${mapped} == image || ${mapped} == image+part ]]; then
      acc_pass "step 5: the restore mapped its memory with no device (${mapped}): no backing serves the guest"
    else
      acc_fail "step 5: no backing serves the guest, but its restore's line names ${mapped:-no mapping}"
    fi
  else
    if [[ ${mapped} == *device* ]]; then
      acc_pass "step 5: the restore mapped its memory from a device (${mapped})"
    else
      acc_fail "step 5: a backing serves the guest, but its restore's line names ${mapped:-no mapping}"
    fi
    pager=$(pager_pid "${restored}")
    if [[ -n ${pager} ]]; then
      kill -KILL "${pager}"
      start_remote || return 1
      expect_sums "step 5: the guest reads on through a replacement with no origin at all" "${first_sums}" "${restored}"
      await_replacement "${restored}" "${pager}"
    else
      acc_fail "step 5: a memory backing of ${restored} names no process"
    fi
  fi
  if (( served_disk )); then
    expect_disk "step 5: the disk reads back from the node's store alone" "${restored}"
    worker=$(disk_pid "${restored}")
    if [[ -n ${worker} ]]; then
      kill -KILL "${worker}"
      start_remote || return 1
      expect_disk "step 5: the disk reads back through a replacement that opened the chain with no origin" "${restored}"
    else
      acc_fail "step 5: no process serves the disk of ${restored}"
    fi
  fi
  if docker unpause "${store_name}" >> "${cli_log}" 2>&1; then
    store_paused=0
    acc_pass "step 5: the store comes back"
  else
    acc_fail "step 5: the store does not come back"
  fi
}

step_6() {
  acc_note "step 6: its helpers die while the daemon is away"
  local vmm remote
  vmm=$(vmm_pid "${restored}")
  acc_stop_checked node
  remote=$(remote_pid)
  if [[ -n ${remote} ]]; then
    kill -KILL "${remote}"
    start_remote || { start_node; return 1; }
  else
    acc_fail "step 6: no remote process to kill"
  fi
  # The remote process needs no daemon to take a guest's memory and its rootfs device back.
  if [[ -n ${vmm} ]] && kill -0 "${vmm}" 2>/dev/null; then
    acc_pass "step 6: a restart of the remote process while no daemon runs ends no guest"
  else
    acc_fail "step 6: the guest's VMM (${vmm:-none}) ended while the daemon was away"
  fi
  start_node
  # The next daemon adopts a guest that never stopped being served.
  acc_expect "step 6: the next daemon adopts the same VMM" "${vmm}" "$(vmm_pid "${restored}")"
  expect_sums "step 6: the guest reads back everything" "${first_sums}" "${restored}"
  if (( served_disk )); then
    expect_disk "step 6: the disk reads back past the page cache" "${restored}"
  fi
  return 0
}

step_7() {
  acc_note "step 7: it pauses and resumes through its filled chain"
  pause_sealed filled "${restored}" || return 1
  succeeds "step 7: it resumes" tenant_settled resume "${restored}"
  expect_sums "step 7: it reads back everything" "${first_sums}" "${restored}"
  acc_expect "step 7: no run ended while its remote process was down" 0 "$(keeper_ends)"
  kill_sandbox "${restored}"
  kill_sandbox "${booted}"
}

run_steps() {
  step_1 || acc_die "step 1 published no checkpoint, which every later step restores"
  step_2 || acc_die "step 2 ended early: every later step reads the guest it restores, through its remote process"
  step_3
  step_4
  step_5
  step_6
  step_7
}

# ---------------------------------------------------------------------------------------------
# Setup.

# Guests are restored over memory backings: the socket check allows for their listeners.
export ACC_PAGED=1
acc_require_socket_fit "${mount_dir}"
acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT

mkdir -p "${data}" "${artifacts}" "${secrets}" "${config_dir}" "${config_dir}/egress-policies" \
  "${hydrated}" "${run_dir}" "${ops}"
chmod 0700 "${secrets}"

# This run's node has no configuration yet, and the runtime profile's names another deployment.
if ! env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${data}" AGENTRUN_ARTIFACT_ROOT="${artifacts}" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1; then
  acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"
fi

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "the template image cannot be copied onto the scratch"
acc_stage_tools "${tools}" "${mount_dir}"
tools="${ACC_TOOLS}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}"
done
cp deploy/deny.always.example "${config_dir}/deny.always"
: > "${config_dir}/internal-allow.list"

start_store

write_node_file
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log")"

acc_start_remote node "${remote_log}" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${run_dir}" node-remote 120 \
  || acc_die "the remote process does not serve: $(tail -n 3 "${remote_log}")"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${run_dir}" node-net 60 \
  || acc_die "the network process does not serve: $(tail -n 3 "${report_dir}/net.log")"
start_node
# A node decodes a template's disk some time after it starts, and a start before that is served
# from the chain. A remote rootfs boots every guest from a device and needs no local disk.
if [[ ${rootfs_source} != remote ]]; then
  acc_wait_overlay_decoded "${node_log}" \
    || acc_die "the node did not decode the template's disk: $(tail -n 3 "${node_log}")"
fi

run_steps
exit

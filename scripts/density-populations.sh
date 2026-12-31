#!/usr/bin/env bash
# How many sandboxes of application templates a host holds at work, on one real node.
#
# It makes the node, the templates and the ladder, and has agentrun-bench-density run each step:
# the creates at once, a rest, windows of work, a rest, the deletes. Everything after a lone `--`
# goes to the bench unchanged, so the load is described there and not here.
#
#   ladder.tsv        a line for each run: creates, times to usable, MiB a sandbox by the host's
#                     memory and by the VMMs' leaves, the host's available share, what is left
#   parts.tsv         the same runs beside each other, by arm and by what each sandbox costs
#   <run>.json        the bench's whole report, <run>.played.tsv the replayed calls, <run>.log
#   metrics/          the node's metrics before and after each run
#
# The ladder ends at the first step that the bench fails, where more creates failed than allowed,
# or where the host's available memory at rest fell below its limit: that is the answer, and a line
# of the summary says which. The bench stops a run itself before the host is out of memory.
#
# A setting is the node's: one run of this script measures one set of settings (--node-setting, and
# --arm names it), with startup snapshots built under it.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'USAGE'
usage: scripts/density-populations.sh --image FILE --mount DIR --aio DIR
         (--firecracker BINARY | --cloud-hypervisor BINARY) [options] [-- BENCH OPTION...]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --aio DIR                 a kit of application templates (scripts/lab/kit-app-templates.sh), or the
                            OCI layout of the application image, of which the kit is made here
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)

  --steps N,N,...           [50,100,200,300,500] the sandboxes of each step of the ladder
  --arms spread,one,boot    [spread] all templates in turn, the first one alone, or boots of all
  --cache cold,...          [cold] the page cache before each burst: cold, first-reads (then the first
                            reads of each memory image) or whole (then every byte of them)
  --drop-files-only         evict the node's own files in place of the host's whole page cache: on a
                            host that others use. It keeps the kernel's cache of names
  --vcpus N --mem-mib N     [2, 4096] the size of the startup snapshots and of the boots
  --node-setting T.KEY=VAL  a line of the node file, VAL as TOML; repeated
  --dense                   the settings of a host that holds 1,000 such sandboxes and more
  --node-disk DIR,...       further data disks, each an empty directory of its own filesystem
  --pool-stock N,N          the node's ready slots and devices [as the node is shipped]
  --before-burst PROGRAM    started before each burst with the run's name, the report directory and
                            the mount; ended with the run (a sampler, a profiler)
  --max-failure-permille N  [10] of a step's creates, before the ladder ends
  --min-available-percent N [10] of the host's memory at rest, before the ladder ends
  --quiet-gate              fail where another node runs on this host [a line of the summary says so]
  --arm NAME                [base] what this run's settings are, for parts.tsv
  --templates N, --data-mib N, --image-env NAME=VALUE, --files DIR, --kit-cache DIR
                            how a kit is made of an OCI layout [20, 50, none, none, the scratch]
  --size SIZE               scratch filesystem size (200G)
  --port-base PORT          first of three loopback ports (2690 + 1000 x the slot)
  --report-dir DIR          where the results go; it holds no run yet (mktemp -d)
  --no-build                use the release binaries as they are
USAGE
  exit 2
}

image="" mount_dir="" aio="" firecracker="" cloud_hypervisor=""
kernel="${AGENTRUN_KERNEL:-}" tools="${AGENTRUN_TOOLS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}" probe_v6="${AGENTRUN_PROBE_V6:-}" dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
steps=50,100,200,300,500 arms=spread caches=cold drop_files_only=0 vcpus=2 mem_mib=4096
node_settings=() dense=0 node_disks="" pool_stock=shipped before_burst=""
max_failure_permille=10 min_available_percent=10 quiet_gate=0 arm=base
kit_args=() kit_cache="" size=200G port_base="" report_dir="" build=1 bench_args=()

while (( $# > 0 )); do
  case "$1" in
    --drop-files-only) drop_files_only=1; shift; continue ;;
    --dense) dense=1; shift; continue ;;
    --quiet-gate) quiet_gate=1; shift; continue ;;
    --no-quiet-gate) quiet_gate=0; shift; continue ;;
    --no-build) build=0; shift; continue ;;
    --) shift; bench_args=("$@"); break ;;
  esac
  (( $# >= 2 )) || usage
  case "$1" in
    --image) image="$2" ;;
    --mount) mount_dir="$2" ;;
    --aio) aio="${2%/}" ;;
    --firecracker) firecracker="$2" ;;
    --cloud-hypervisor) cloud_hypervisor="$2" ;;
    --kernel) kernel="$2" ;;
    --tools) tools="$2" ;;
    --probe-v4) probe_v4="$2" ;;
    --probe-v6) probe_v6="$2" ;;
    --dns-resolver) dns_resolver="$2" ;;
    --steps) steps="$2" ;;
    --arms) arms="$2" ;;
    --cache) caches="$2" ;;
    --vcpus) vcpus="$2" ;;
    --mem-mib) mem_mib="$2" ;;
    --node-setting) node_settings+=("$2") ;;
    --node-disk) node_disks="$2" ;;
    --pool-stock) pool_stock="$2" ;;
    --before-burst) before_burst="$2" ;;
    --max-failure-permille) max_failure_permille="$2" ;;
    --min-available-percent) min_available_percent="$2" ;;
    --arm) arm="$2" ;;
    --templates | --data-mib | --image-env | --files) kit_args+=("$1" "$2") ;;
    --kit-cache) kit_cache="$2" ;;
    --size) size="$2" ;;
    --port-base) port_base="$2" ;;
    --report-dir) report_dir="$2" ;;
    *) usage ;;
  esac
  shift 2
done

# ---- the request, before anything of the host is touched -----------------------------------------
wrong() { printf 'density-populations: %s\n' "$*" >&2; usage; }
for value in "${image}" "${mount_dir}" "${aio}" "${kernel}" "${tools}" "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || wrong "one of the required options is missing"
done
[[ -n "${firecracker}" ]] || [[ -n "${cloud_hypervisor}" ]] || firecracker="${AGENTRUN_FIRECRACKER:-}"
[[ -n "${firecracker}${cloud_hypervisor}" ]] || wrong "name --firecracker or --cloud-hypervisor"
[[ -z "${firecracker}" || -z "${cloud_hypervisor}" ]] || wrong "a run measures one VMM"
for number in "${vcpus}" "${mem_mib}" "${max_failure_permille}" "${min_available_percent}"; do
  [[ "${number}" =~ ^[0-9]+$ ]] || wrong "${number} is no number"
done
[[ "${steps}" =~ ^[1-9][0-9]*(,[1-9][0-9]*)*$ ]] || wrong "--steps ${steps} is no list of numbers"
[[ "${arms}" =~ ^(spread|one|boot)(,(spread|one|boot))*$ ]] || wrong "--arms ${arms}: each is spread, one or boot"
[[ "${caches}" =~ ^(cold|first-reads|whole)(,(cold|first-reads|whole))*$ ]] \
  || wrong "--cache ${caches}: each is cold, first-reads or whole"
[[ "${pool_stock}" == shipped || "${pool_stock}" =~ ^[0-9]+,[0-9]+$ ]] || wrong "--pool-stock ${pool_stock}"
[[ "${arm}" =~ ^[A-Za-z0-9._-]+$ ]] || wrong "--arm ${arm} is no name of a file"
for setting in ${node_settings[@]+"${node_settings[@]}"}; do
  [[ "${setting}" =~ ^[a-z_]+(\.[a-z_]+)+=.+$ ]] || wrong "--node-setting ${setting} is no TABLE.KEY=VALUE"
done
IFS=, read -r -a steps <<< "${steps}"
IFS=, read -r -a arms <<< "${arms}"
IFS=, read -r -a caches <<< "${caches}"
IFS=, read -r -a node_disks <<< "${node_disks}"
if [[ -n "${report_dir}" && -e "${report_dir}/ladder.tsv" ]]; then
  printf 'density-populations: %s holds a run already\n' "${report_dir}" >&2
  exit 2
fi
most=0
for step in "${steps[@]}"; do (( step <= most )) || most="${step}"; done

acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2690)"
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked
[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/density-populations.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"
mkdir -p "${report_dir}/metrics"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"

acc_require_host curl openssl python3 jq fuser ss mount df
if [[ -n "${cloud_hypervisor}" ]]; then
  acc_require_cloud_hypervisor "${cloud_hypervisor}" "${kernel}"
  backend=cloud-hv vmm="${ACC_CLOUD_HYPERVISOR}" kernel="${ACC_CLOUD_HYPERVISOR_KERNEL:-${kernel}}"
else
  acc_require_agentrun_runtime "${firecracker}" "${kernel}" || acc_die "the Firecracker and kernel pair is not this tree's"
  backend=firecracker vmm="${ACC_FIRECRACKER:-${firecracker}}" kernel="${ACC_KERNEL:-${kernel}}"
fi
acc_require_file "--tools" "${tools}"
acc_require_socket_fit "${mount_dir}"
[[ -z "${before_burst}" || -x "${before_burst}" ]] || acc_die "--before-burst ${before_burst} is no program"
for port in "${port_base}" $(( port_base + 1 )) $(( port_base + 2 )); do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
alone=yes
if ! acc_alone "at start"; then
  alone=no
  (( ! quiet_gate )) || acc_die "another node runs on this host, and --quiet-gate asks for none"
fi

# What the node will charge for the largest step, before anybody waits for it.
overhead_mib=$(( 48 + 16 * mem_mib / 1024 + 4 * vcpus + 15 ))
acc_note "the largest step: ${most} sandboxes of ${vcpus} vCPU and ${mem_mib} MiB, each charged ${overhead_mib} MiB beside its guest"
acc_note "the host: $(nproc) CPUs, $(awk '/^MemTotal/ {printf "%d", $2 / 1024}' /proc/meminfo) MiB, swap $(awk 'NR > 1 {n++} END {print n ? "ACTIVE: no figure of this run is a result" : "off"}' /proc/swaps), $(uname -r)"

if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-bench > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
fi

before_pid=""
end_before_burst() {
  [[ -n "${before_pid}" ]] || return 0
  kill -TERM -- "-${before_pid}" 2>/dev/null || kill -TERM "${before_pid}" 2>/dev/null
  wait "${before_pid}" 2>/dev/null
  before_pid=""
}

# One order: the VMMs, then the remote process's backings and its stock of devices, then the remote
# process. Only the process that made a stocked device can give it back.
teardown() {
  end_before_burst
  acc_stop_checked node
  acc_kill_on_scratch "${vmm}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${vmm}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_alone "at end" || true
  acc_result "density populations" "${report_dir}"
  exit $?
}
acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "cannot make the scratch filesystem ${image} at ${mount_dir}"
trap teardown EXIT
mount_dir="${ACC_SCRATCH_MOUNT}"
secrets="${mount_dir}/secrets" config_dir="${mount_dir}/config" data_dir="${mount_dir}/node"
node_toml="${config_dir}/node.toml"
mkdir -p "${data_dir}" "${mount_dir}/artifacts" "${secrets}" "${config_dir}"
chmod 0700 "${secrets}"
env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${data_dir}" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep -E '^FAIL' "${report_dir}/doctor.log" | tr '\n' ' ')"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "cannot stage the tools drive ${tools}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do acc_secret "${secrets}/${name}"; done
cp deploy/deny.always.example "${config_dir}/deny.always"

# ---- the templates -------------------------------------------------------------------------------
kit="${aio}"
if [[ ! -f "${aio}/templates.json" ]]; then
  acc_note "making the kit of application templates from ${aio} (kit.log)"
  kit_out="${kit_cache:-${mount_dir}}/aio-kit"
  scripts/lab/kit-app-templates.sh --oci "${aio}" --out "${kit_out}" --bin "${bin}" \
    ${kit_args[@]+"${kit_args[@]}"} > "${report_dir}/kit.log" 2>&1 \
    || acc_die "the kit was not made: $(tail -n 2 "${report_dir}/kit.log" | tr '\n' ' ')"
  kit="$(readlink -f "${kit_out}/current")"
elif (( ${#kit_args[@]} > 0 )); then
  acc_die "${aio} is a kit already: --templates, --data-mib, --image-env and --files make one of an OCI layout"
fi
for file in templates.json "templates-${backend}.toml" settle.toml; do acc_require_file "the kit's" "${kit}/${file}"; done
mapfile -t templates < <(jq -r '.templates[].name' "${kit}/templates.json")

# ---- the node ------------------------------------------------------------------------------------
quoted() { printf '"%s"' "$1"; }
set_toml() { acc_toml_set "${node_toml}" "$@"; }
cp deploy/agentrund.example.toml "${node_toml}"
for table in tls network.ingress.tls capacity.disk.volumes artifact_storage.origin template.artifacts \
  template.startup_settle auth.tenants; do
  acc_toml_drop "${node_toml}" "${table}"
done
: > "${config_dir}/internal-allow.list"
acc_node_dirs "${node_toml}" "${data_dir}"
set_toml node run_dir "$(quoted "${mount_dir}/run")"
set_toml api listen "$(quoted "127.0.0.1:${port_base}")"
set_toml api advertise "$(quoted "127.0.0.1:${port_base}")"
set_toml api transport '"loopback-cleartext"'
set_toml vmm backend "$(quoted "${backend}")"
set_toml vmm tools_drive "$(quoted "$(readlink -f "${ACC_TOOLS:-${tools}}")")"
vmm_table=vmm.firecracker
if [[ "${backend}" == cloud-hv ]]; then
  vmm_table=vmm.cloud_hv
  grep -qxF '[vmm.cloud_hv]' "${node_toml}" || printf '\n[vmm.cloud_hv]\n' >> "${node_toml}"
fi
set_toml "${vmm_table}" binary "$(quoted "$(readlink -f "${vmm}")")"
set_toml "${vmm_table}" kernel "$(quoted "$(readlink -f "${kernel}")")"
set_toml artifact_storage root "$(quoted "${mount_dir}/artifacts")"
set_toml capacity.disk node_reserve_mib 0
set_toml hydration dirs '[]'
set_toml remote_block sparse_cache_dir "$(quoted "${data_dir}/sparse-chunks")"
set_toml remote_block.range_provider bind_addr "$(quoted "127.0.0.1:$(( port_base + 2 ))")"
set_toml network internal_allow_file "$(quoted "${config_dir}/internal-allow.list")"
set_toml network deny_always_file "$(quoted "${config_dir}/deny.always")"
set_toml network.audit file "$(quoted "${mount_dir}/run/net/egress-audit.jsonl")"
set_toml network.ingress transport '"loopback-cleartext"'
set_toml network.ingress listen "$(quoted "127.0.0.1:$(( port_base + 1 ))")"
set_toml network.ingress advertise "$(quoted "127.0.0.1:$(( port_base + 1 ))")"
set_toml network.ingress forwarded_metadata_key_file "$(quoted "${secrets}/ingress-forwarding-key")"
set_toml network.native dns_resolver "$(quoted "${dns_resolver}")"
set_toml network.probes ipv4_endpoint "$(quoted "${probe_v4}")"
set_toml network.probes ipv6_endpoint "$(quoted "${probe_v6}")"
ACC_POOL_STOCK="${pool_stock}" acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
set_toml auth admin_token_file "$(quoted "${secrets}/admin-token")"
set_toml auth control_token_file "$(quoted "${secrets}/control-token")"
acc_ticket_keys "${node_toml}" "${secrets}"
if (( dense )); then
  # Each is refused or missed at a full host's scale: the memory and the disks are sold more often,
  # a burst waits for no egress worker, and one restore more than the gate holds is not refused.
  set_toml capacity.memory overcommit 16.0
  set_toml capacity.disk overcommit 4.0
  set_toml network.native.workers spare_groups 30
  (( most <= 1024 )) || set_toml node max_concurrent_restores "$(( most + 30 ))"
fi
disks=()
for disk in "${node_disks[@]}"; do
  [[ -n "${disk}" ]] || continue
  [[ -d "${disk}" && -z "$(ls -A "${disk}")" ]] || acc_die "--node-disk ${disk} is no empty directory"
  disks+=("$(quoted "$(readlink -f "${disk}")")")
done
(( ${#disks[@]} == 0 )) || set_toml node data_dirs "[$(IFS=,; printf '%s' "$(quoted "${data_dir}"),${disks[*]}")]"
for setting in ${node_settings[@]+"${node_settings[@]}"}; do
  path="${setting%%=*}"
  set_toml "${path%.*}" "${path##*.}" "${setting#*=}"
done
printf '\n[[auth.tenants]]\nname = "%s"\ntoken_file = "%s"\n' \
  "$(jq -r '.tenant // "t0a1b2c3"' "${kit}/templates.json")" "${secrets}/tenant-token" >> "${node_toml}"
cat "${kit}/templates-${backend}.toml" "${kit}/settle.toml" >> "${node_toml}"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"

last_of() { acc_log_plain "$1" 2>/dev/null | tail -n 3 | tr '\n' ' '; }
acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 || acc_die "the remote process does not serve: $(last_of "${report_dir}/remote.log")"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 || acc_die "the network process does not listen: $(last_of "${report_dir}/net.log")"
acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,warn" "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${port_base}" node 240 || acc_die "the node does not listen: $(last_of "${report_dir}/node.log")"
acc_wait_ready "${port_base}" node 1800 || acc_die "the node is not ready: $(last_of "${report_dir}/node.log")"
acc_wait_templates "${report_dir}/node.log" || acc_die "the node does not hold its templates"
endpoint="http://127.0.0.1:${port_base}"
IFS=$'\t' read -r node_id system_dir _ <<< "$(acc_node_names "${report_dir}/node.log")"
cgroup="${ACC_CGROUP_MOUNT:-/sys/fs/cgroup}/$(_acc_cgroup_group "${node_id}" "${system_dir}")"
[[ -d "${cgroup}/vms" ]] || acc_die "the node's cgroup ${cgroup} holds no VMMs: no figure of a leaf could be read"

# ---- the startup snapshots -----------------------------------------------------------------------
if [[ " ${arms[*]} " != " boot " ]]; then
  for template in "${templates[@]}"; do
    status="$(ACC_HTTP_SECS=900 acc_http POST "${endpoint}/v1/templates/${template}/startup" "${secrets}/admin-token" \
      "{\"vcpus\": ${vcpus}, \"mem_mib\": ${mem_mib}}" "${report_dir}/startup-${template}.json")"
    [[ "${status}" == 200 ]] \
      || acc_die "the startup snapshot of ${template} was not built: ${status} $(head -c 400 "${report_dir}/startup-${template}.json")"
  done
  # A build whose settle failed was captured with its services still starting: every restore pays.
  source scripts/aio-templates.sh
  failures="$(aio_settle_failures "${report_dir}/node.log")"
  [[ "${failures}" == 0 ]] || acc_die "${failures} settle commands of the builds failed"
  acc_pass "${#templates[@]} startup snapshots are built and settled"
fi

# prepare_cache <cold|first-reads|whole>: the page cache that the next burst meets. Last before it.
prepare_cache() {
  local path
  for path in "${mount_dir}" "${node_disks[@]}"; do [[ -z "${path}" ]] || sync -f "${path}"; done
  (( drop_files_only )) || echo 3 > /proc/sys/vm/drop_caches || return 1
  python3 -I - "$1" "${drop_files_only}" "${data_dir}" "${node_disks[@]}" <<'PY'
import glob, json, os, sys

mode, files_only, roots = sys.argv[1], sys.argv[2] == "1", [root for root in sys.argv[3:] if root]
if files_only:
    for root in roots:
        for top, _, names in os.walk(root):
            for name in names:
                try:
                    fd = os.open(os.path.join(top, name), os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
                except OSError:
                    continue
                try:
                    os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
                except OSError:
                    pass
                finally:
                    os.close(fd)
if mode == "cold":
    sys.exit(0)


def extents(fd):
    at, size = 0, os.fstat(fd).st_size
    while at < size:
        try:
            start = os.lseek(fd, at, os.SEEK_DATA)
        except OSError:
            return
        at = os.lseek(fd, start, os.SEEK_HOLE)
        yield start, at - start


read = images = 0
for path in (found for root in roots for found in glob.glob(root + "/flat-memory/*/entry.json")):
    with open(path, encoding="utf-8") as handle:
        entry = json.load(handle)
    fd = os.open(os.path.join(os.path.dirname(path), entry["image"]), os.O_RDONLY)
    runs = extents(fd) if mode == "whole" else [(run["offset"], run["len"]) for run in entry.get("read_first") or []]
    before = read
    for offset, length in runs:
        while length > 0:
            got = len(os.pread(fd, min(length, 8 << 20), offset))
            if got == 0:
                sys.exit(f"{path}: a read at {offset} is past the image's end")
            read, offset, length = read + got, offset + got, length - got
    images += read > before
    os.close(fd)
if read == 0:
    sys.exit("no memory image was read: the burst would meet a cold cache and say it met a warm one")
print(f"{images} images, {read >> 20} MiB read", file=sys.stderr)
PY
}

scrape() { # <run> <before|after>
  curl -sS --max-time 10 -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    -o "${report_dir}/metrics/$1.$2.prom" "${endpoint}/metrics" 2>> "${report_dir}/scrape.log" \
    || acc_note "$1: the node did not answer its scrape $2 the run"
}

# ladder_line <run> <arm> <cache> <report>: the line of a run; what the report has not is a dash.
ladder_line() {
  python3 -I - "$1" "$2" "$3" "$4" "${alone}" "${report_dir}/ladder.tsv" <<'PY'
import json, os, sys

run, arm, cache, path, alone, table = sys.argv[1:7]
with open(path, encoding="utf-8") as handle:
    report = json.load(handle)
burst, windows = report.get("burst") or {}, report.get("windows") or []
idle = next((window for window in windows if window.get("kind") == "idle"), {})
work = [window for window in windows if window.get("kind") in ("work", "replay")]


def of(value, *names):
    for name in names:
        value = value.get(name) if isinstance(value, dict) else None
    return "-" if value is None else round(value, 1) if isinstance(value, float) else value


columns = [("run", run), ("arm", arm), ("cache", cache)]
columns += [(name, of(burst, name)) for name in ("asked", "created", "usable", "wrong_template")]
columns += [(f"{step}_{rank}_us", of(burst, f"{step}_us", rank)) for step in ("create", "usable") for rank in ("p50", "p99")]
for name, window in (("idle", idle), ("work", work[-1] if work else {})):
    columns += [(f"{name}_{cost}", of(window, "cost", cost)) for cost in ("host_mib", "leaf_mib", "available_percent")]
columns += [("steady", of(report, "climb", "steady")), ("alone", alone)]
new = not os.path.exists(table)
with open(table, "a", encoding="utf-8") as out:
    if new:
        out.write("\t".join(name for name, _ in columns) + "\n")
    out.write("\t".join(str(value) for _, value in columns) + "\n")
PY
}

# ---- the ladder ----------------------------------------------------------------------------------
reports=()
ladder() { # status 1 where the ladder ends
  local step="$1" mode="$2" cache="$3" run="$2-$3-$1" status=0 name created available
  local -a which=(--kit "${kit}")
  if [[ "${mode}" == one ]]; then
    name="$(jq -r '.templates[0] | "\(.name)=\(.id)"' "${kit}/templates.json")"
    which=(--template "${name}" --gateway-port "$(jq .gateway_port "${kit}/templates.json")"
      --business-port "$(jq .business_port "${kit}/templates.json")")
  fi
  [[ "${mode}" != boot ]] || which+=(--start boot --vcpus "${vcpus}" --mem-mib "${mem_mib}")
  prepare_cache "${cache}" 2>> "${report_dir}/cache.log" \
    || { acc_fail "${run}: the page cache was not prepared: $(tail -n 1 "${report_dir}/cache.log")"; return 1; }
  if [[ -n "${before_burst}" ]]; then
    setsid "${before_burst}" "${run}" "${report_dir}" "${mount_dir}" > "${report_dir}/${run}.before-burst.log" 2>&1 &
    before_pid=$!
  fi
  scrape "${run}" before
  "${bin}/agentrun-bench-density" run --endpoint "${endpoint}" --token-file "${secrets}/tenant-token" \
    "${which[@]}" --creates "${step}" --arm "${arm}" --min-available-percent "${min_available_percent}" \
    --system-dir "${system_dir}" --cgroup "${cgroup}" \
    --node-config "${node_toml}" --node-log "${report_dir}/node.log" --others "${report_dir}/${run}.others.tsv" \
    --played "${report_dir}/${run}.played.tsv" --log "${report_dir}/${run}.events" --output "${report_dir}/${run}.json" \
    ${bench_args[@]+"${bench_args[@]}"} > "${report_dir}/${run}.log" 2>&1 || status=$?
  scrape "${run}" after
  end_before_burst
  if [[ ! -s "${report_dir}/${run}.json" ]]; then
    acc_fail "${run}: the bench wrote no report: $(tail -n 2 "${report_dir}/${run}.log" | tr '\n' ' ')"
    return 1
  fi
  reports+=("${report_dir}/${run}.json")
  ladder_line "${run}" "${mode}" "${cache}" "${report_dir}/${run}.json" || acc_fail "${run}: its line was not written"
  if (( status != 0 )); then
    acc_fail "${run}: $(grep '^FAILED' "${report_dir}/${run}.log" | tr '\n' ' ')"
    return 1
  fi
  created="$(jq -r '.burst.usable // 0' "${report_dir}/${run}.json")"
  if (( (step - created) * 1000 > max_failure_permille * step )); then
    acc_note "${run}: the ladder ends: $(( step - created )) of ${step} creates failed"
    return 1
  fi
  available="$(jq -r '[.windows[] | select(.kind == "idle") | .cost.available_percent][0] // 100 | floor' "${report_dir}/${run}.json")"
  acc_pass "${run}: ${created} sandboxes held, ${available} % of the host's memory available at rest"
  if (( available < min_available_percent )); then
    acc_note "${run}: the ladder ends: less than ${min_available_percent} % of the host's memory is available"
    return 1
  fi
}

for mode in "${arms[@]}"; do
  for cache in "${caches[@]}"; do
    for step in "${steps[@]}"; do
      ladder "${step}" "${mode}" "${cache}" || break
    done
  done
done
(( ${#reports[@]} == 0 )) || "${bin}/agentrun-bench-density" parts "${reports[@]}" > "${report_dir}/parts.tsv" 2>> "${report_dir}/parts.log" \
  || acc_fail "parts.tsv was not written: $(tail -n 1 "${report_dir}/parts.log")"
# The teardown runs on exit and prints the verdict.
exit 0

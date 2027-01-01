#!/usr/bin/env bash
# The functional regression of one tree on a Linux/KVM host: every acceptance drill, then ci.sh and
# the privileged Linux suites, with the drills run in lanes that share nothing a host has one of.
#
# usage: scripts/regression.sh [--tree DIR] [--drills all|NAME,...] [--lanes N] [--kvm-slot 0|auto]
#          [--envd BIN] [--e2b-python PATH] [--suites] [--source FILE]
#          [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
#          [--firecracker BINARY] [--kernel VMLINUX] [--busybox BIN] [--bwrap BIN] [--tools IMAGE]
#          [--rootfs IMAGE] [--cloud-hypervisor BINARY] [--cloud-hypervisor-kernel KERNEL]
#          [--kernel-source-dir DIR] [--report-dir DIR] [--scratch-dir DIR] [--images DIR[,DIR...]]
#          [--mount-root DIR] [--oci-cache DIR] [--ci-tmpdir DIR] [--exec-samples N]
#          [--transfer-bytes N] [--handoff-stops SPEC] [--android-kernel VMLINUX --android-oci LAYOUT]
#          [--macos-inputs DIR]
#          [--store-postgres FILE [--postgres-stop CMD --postgres-start CMD]] [--changed COMMIT]
#          [--pool-stock SLOTS,DEVICES|shipped] [--strict] [--aio-latest] [--base REPORT_DIR]
#          [--no-build] [--prepare-host]
#        scripts/regression.sh --list | --changed COMMIT --list
#
#   --tree DIR            the checkout whose binaries and drills are tested (default this one)
#   --drills all|NAME,... the drills to run (default all); `ci` and `suites` name those items
#   --changed COMMIT      only the drills that the files changed since COMMIT can break, by the table
#                         in reg_drills_of; a file the table does not know selects every drill. Before a
#                         release the whole list runs
#   --list                name the selected drills with the nodes each takes, and end
#   --lanes N             drills at once (default 3); the drills with the most nodes start first, or
#                         those that took longest in --base
#   --store-postgres FILE a file with the URL of a PostgreSQL that cell-postgres and cell-store put a
#                         schema of their own into; without it both are skipped
#   --postgres-stop CMD, --postgres-start CMD
#                         stop and start that database; without them cell-store is skipped
#   --android-kernel VMLINUX, --android-oci LAYOUT
#                         the kernel of build-kernel.sh --recipe android-x86_64, and an OCI layout that
#                         holds one 64-bit Redroid image; without both, the android drills are skipped
#   --macos-inputs DIR    disk.raw (a prepared macOS disk), runtime.json, firmware.fd and agent-disk.img;
#                         without it, the macos drill is skipped
#   --kvm-slot 0|auto     the native plane linux-kvm's node takes: auto (the default), the first
#                         free one, or a number to insist on that plane and stop where it is held
#   --envd BIN            the e2b daemon (with BIN.manifest beside it) the e2b drills' tools drive
#                         carries; without it those drills are skipped
#   --e2b-python PATH     a Python holding the qualified e2b SDK (AGENTRUN_E2B_PYTHON)
#   --suites              also run the privileged Linux suites, last and alone
#   --source FILE         the profile the inputs default from, in place of the tree's .env: a
#                         runtime profile prepare-agentrun-runtime.sh printed, or a machine profile
#                         (KEY=value lines); every item reads it too. Exported values still win
#   --probe-v4, --probe-v6, --dns-resolver   reachable endpoints for the nodes' network probes
#   --firecracker, --kernel, --rootfs   the published runtime pair and the template image every
#                         drill takes
#   --busybox BIN         a static busybox the tools drives are built with, from the tree, so the
#                         guest agent tested is the tree's
#   --bwrap BIN           a static bwrap (scripts/guest/build-bubblewrap.sh) every tools drive
#                         carries; without it build-tools-drive.sh builds one, which fetches the
#                         pinned bubblewrap release
#   --tools IMAGE         a prepared tools drive, used only without --busybox; given without
#                         --busybox, it also sets aside an AGENTRUN_BUSYBOX the environment names
#   --cloud-hypervisor    a published Cloud Hypervisor; without it, one is built (once, lazily,
#                         only if a selected drill's name holds `cloudhv`) beside --firecracker
#   --cloud-hypervisor-kernel   the Cloud Hypervisor recipe's kernel (its own, not Firecracker's);
#                         without it, the one prepare-agentrun-runtime.sh published beside --kernel
#                         at the same pin. Without either, every cloudhv drill fails
#   --kernel-source-dir DIR   a guest-kernel source checkout, for a --tree whose kernel is not
#                         built yet (passed to that tree's prepare-agentrun-runtime.sh)
#   --report-dir DIR      the report (default <scratch>/report)
#   --scratch-dir DIR     where the run's work goes, on a real disk
#                         (default ${AGENTRUN_SCRATCH:-/var/tmp}/agentrun-regression.<time>)
#   --images DIR[,DIR...] directories for the drills' scratch images, taken in turn, so drills at
#                         once spread over disks (default <scratch>/images)
#   --mount-root DIR      where drills mount their scratch, short and outside /tmp
#                         (default /mnt/ar-<pid>)
#   --oci-cache DIR       where the OCI layouts are saved once per host
#                         (default /var/lib/agentrun/acceptance/oci)
#   --ci-tmpdir DIR       the temporary directory (TMPDIR) of the ci item, on a disk with room for
#                         its builds. Every account can enter it: its tests run VMMs and a database
#                         server under other accounts, and a home directory often admits its owner alone
#   --exec-samples N      the exec level's samples in linux-kvm (AGENTRUN_EXEC_SAMPLES)
#   --transfer-bytes N    accepted and not used here: this tree builds no guest transfer bench,
#                         which linux-kvm counts as unported
#   --handoff-stops SPEC  cell-migration's stop table (AGENTRUN_HANDOFF_STOPS)
#   --pool-stock S,D      what each node keeps ready: S network slots and as many idle VMM processes,
#                         and D ublk devices (default 8,64: ACC_POOL_STOCK); `shipped` keeps the
#                         depths of the node's own file, over two thousand idle VMM processes for
#                         each node, for a measurement on a large host that runs nothing else
#   --aio-latest          the newest release of the AIO image, not the pinned one
#   --strict              a step AgentRun cannot take yet (scripts/unported-steps.tsv) fails its item
#                         too (ACC_STRICT=1): the run before a release
#   --base REPORT_DIR     the report of an earlier run, of the commit this one is compared with: for
#                         each item the steps are named that fail here and did not fail there
#   --no-build            use the tree's release binaries as they are
#   --prepare-host        make the host accounts and the /dev/userfaultfd grant first
#                         (agentrund --setup-host); off by default
#
# Every input flag defaults to its runtime profile variable (AGENTRUN_FIRECRACKER, AGENTRUN_KERNEL,
# AGENTRUN_BUSYBOX, AGENTRUN_BWRAP, AGENTRUN_TOOLS, AGENTRUN_ROOTFS, AGENTRUN_PROBE_V4, AGENTRUN_PROBE_V6, AGENTRUN_DNS_RESOLVER,
# AGENTRUN_CLOUD_HYPERVISOR, AGENTRUN_CLOUD_HYPERVISOR_KERNEL, AGENTRUN_E2B_PYTHON). The deployment's
# own keys (AGENTRUN_CONFIG, _DATA_DIR, _ARTIFACT_ROOT, _ENDPOINT, the token files) name another
# deployment's node: every item gets them empty, which no profile an item reads fills again, so
# linux-kvm runs a node of its own. AGENTRUN_AIO_IMAGE names the AIO image; its default is a digest,
# so that two runs of a comparison test one image, and --aio-latest takes the newest release instead.
#
# The phases: first, alone, linux-kvm and linux-kvm-cloudhv (they measure latency, so they run
# beside nothing); then every other drill in lanes, with ci.sh beside them at the scheduler's own
# priority (its tests touch no host network); last, alone, the privileged suites (they make and
# tear down host network state of their own).
#
# Each drill claims its own planes (ACC_SLOT=auto), so drills in two lanes take two sets of
# planes, node names and loopback ports, and a drill that finds a plane taken takes the next free
# one or stops before it touches anything. A tree whose drills claim no slot (an older one, for an
# A/B) has its drills run one at a time on the first planes, which the runner holds for each
# drill while it runs. Each node keeps a small stock of network slots, devices and VMM processes
# (--pool-stock), however many lanes run, so a drill takes of its host what its own sandboxes need.
# A number from here is therefore not comparable with one of a node with the shipped stocks. This
# is a pass/fail gate.
#
# The report: summary.txt (a line per item, then the RESULT line), regression.tsv (a row per item:
# name, status, seconds, the slot it ran in, its steps failed, unported and skipped, its result),
# <drill>/ (each drill's own report) and <item>.log. An item's result is the last RESULT line of its
# log, and its status comes from that line's counts and its exit: FAIL, PARTIAL when nothing failed
# and a step did not run because AgentRun lacks what it needs, PASS, or SKIP. The row `devices` is
# no item: it fails where the host has ublk devices of this run left at its end. Exit 0 when no item
# failed, 1 when any did, 2 on a usage error.
#
# Deliberately no `set -e`: an item that fails never stops the run; only a precondition does.
set -uo pipefail
export LC_ALL=C

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
self_tree="$(cd "${here}/.." && pwd)"
# --source FILE is the profile the library reads in place of the tree's .env, so it is taken
# before the library is sourced, by its absolute name: every item, which sources the library
# again from its own tree, reads it too.
for (( arg = 1; arg < $#; arg++ )); do
  if [[ "${!arg}" == --source ]]; then
    next=$(( arg + 1 ))
    source_dir="$(cd "$(dirname "${!next}")" 2>/dev/null && pwd)" || source_dir="$(dirname "${!next}")"
    export AGENTRUN_ENV_FILE="${source_dir}/$(basename "${!next}")"
  fi
done
cd "${self_tree}" || exit 2
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh

# The drills, in the order of the report.
REG_DRILLS=(
  linux-kvm cell-warm cell-join overlay-template
  managed-template paged-device paged-flat hydration-device
  hydration-remote cell cell-collection cell-migration
  cell-migration-s3 cell-migration-held cell-migration-mounts cell-migration-toolkits
  cell-mounts cell-e2b oci-template
  native-egress native-epoch disk-pressure class
  guest-health sentry scratch-disk capture-trim
  capture-trim-served cloudhv cloudhv-served cloudhv-driver
  cell-cloudhv cell-e2b-cloudhv cell-migration-cloudhv
  linux-kvm-cloudhv paged-device-cloudhv paged-flat-cloudhv sentry-cloudhv
  aio cell-host-loss cell-lifecycle cell-fault cell-replicas cell-postgres cell-store cell-burst
  cell-renewals cell-versions cell-versions-cloudhv
  android cell-android macos
)
# The options of the cell drill that no entry above uses, each with the reason.
# --join-cold --toolkit-measure --memory-burst --placement: measurements, no verdict
# --paused-relief: disk-pressure covers the relief on one node
# --postgres-failover: needs a second database host
# --keep --size --scratch-fs --port-base --version-creates: how a run is set up
# The OCI layouts the template drills read, each saved once per host from the host's docker.
REG_OCI_IMAGES=(ubuntu=ubuntu:24.04 debian=debian:bookworm-slim alpine=alpine:3.20 python=python:3.12-alpine)
# The AIO image, release 1.11.0.
REG_AIO_IMAGE=ghcr.io/agent-infra/sandbox@sha256:6328d7fd2f0ff0b4c147c3d05b3df1ce331f4a482eb6e550ecd64ed1fcf906e7

# drill_planes <name>: the native planes a drill's nodes take, what acc_slot_claim is called with.
drill_planes() {
  case "$1" in
    cell-warm | cell-join | cell-migration | cell-migration-s3 | cell-migration-held | cell-migration-cloudhv) echo 3 ;;
    cell-migration-mounts | cell-migration-toolkits | cell-mounts) echo 3 ;;
    cell-host-loss) echo 3 ;;
    managed-template | cell-lifecycle | cell-fault | cell-postgres | cell-store | cell-renewals) echo 2 ;;
    cell-versions | cell-versions-cloudhv | cell-android) echo 2 ;;
    cloudhv-driver) echo 0 ;;
    *) echo 1 ;;
  esac
}

# reg_tag <name>: a drill's short tag, which names its mount (a pager's socket lives under the
# mount, and a unix socket path holds 107 bytes).
reg_tag() {
  case "$1" in
    linux-kvm) echo kvm ;; linux-kvm-cloudhv) echo kvc ;;
    paged-device) echo pcd ;; paged-flat) echo pcf ;;
    paged-device-cloudhv) echo chp ;; paged-flat-cloudhv) echo chf ;;
    hydration-device) echo hyd ;; hydration-remote) echo hyr ;;
    class) echo cls ;; disk-pressure) echo dsk ;; guest-health) echo gh ;;
    scratch-disk) echo scr ;; capture-trim) echo ctr ;; capture-trim-served) echo cts ;;
    sentry) echo snt ;; sentry-cloudhv) echo snc ;;
    native-egress) echo neg ;; native-epoch) echo nep ;;
    cloudhv) echo chv ;; cloudhv-served) echo chs ;; cloudhv-driver) echo chd ;;
    overlay-template) echo ovt ;; oci-template) echo oci ;; managed-template) echo mgt ;; aio) echo aio ;;
    cell) echo cel ;; cell-collection) echo ccl ;; cell-warm) echo cw ;; cell-join) echo cj ;;
    cell-migration) echo cm ;; cell-migration-s3) echo cms ;; cell-migration-held) echo cmh ;;
    cell-migration-mounts) echo cmm ;; cell-migration-toolkits) echo cmt ;; cell-mounts) echo cmo ;;
    cell-e2b) echo ce ;; cell-cloudhv) echo cch ;; cell-e2b-cloudhv) echo cec ;;
    cell-migration-cloudhv) echo cmc ;;
    cell-host-loss) echo chl ;; cell-lifecycle) echo clc ;; cell-fault) echo cft ;; cell-replicas) echo crp ;;
    cell-postgres) echo cpg ;; cell-store) echo cst ;; cell-burst) echo cbu ;; cell-renewals) echo crn ;;
    cell-versions) echo cdv ;; cell-versions-cloudhv) echo cvc ;;
    android) echo adr ;; cell-android) echo cad ;; macos) echo mac ;;
    *) echo "$1" ;;
  esac
}

# reg_script <name>: the script a drill runs, relative to the tree.
reg_script() {
  case "$1" in
    linux-kvm | linux-kvm-cloudhv) echo scripts/linux-kvm-acceptance.sh ;;
    paged-*) echo scripts/paged-checkpoint-acceptance.sh ;;
    hydration-*) echo scripts/hydration-acceptance.sh ;;
    cell | cell-*) echo scripts/managed-cell-acceptance.sh ;;
    capture-trim-served) echo scripts/capture-trim-acceptance.sh ;;
    sentry-cloudhv) echo scripts/sentry-acceptance.sh ;;
    cloudhv | cloudhv-served) echo scripts/cloudhv-acceptance.sh ;;
    cloudhv-driver) echo scripts/cloudhv-driver-acceptance.sh ;;
    ci) echo scripts/ci.sh ;;
    suites) echo scripts/linux-suites.sh ;;
    *) echo "scripts/$1-acceptance.sh" ;;
  esac
}

# reg_drills_of <file>: the drills that a change of a file can break: names, `none`, or `all` for a
# file that is not here. Whatever every drill runs is not here on purpose.
reg_drills_of() {
  case "$1" in
    *.md | skills/* | fixtures/* | .github/* | crates/*/*/tests/* | *.test.rs | *.test.py) echo none ;;
    crates/control-plane/sim/* | crates/control-plane/operator/* | crates/tools/* | crates/data-plane/desktop-gateway/*) echo none ;;
    crates/control-plane/store/*) echo cell cell-collection cell-lifecycle cell-postgres cell-store cell-versions ;;
    crates/control-plane/collector/*) echo cell-collection ;;
    crates/control-plane/derived/*) echo cell cell-warm cell-replicas ;;
    crates/control-plane/e2b/*) echo cell-e2b cell-e2b-cloudhv ;;
    crates/control-plane/admin/*) echo cell-warm cell-join cell-migration cell-host-loss cell-lifecycle ;;
    crates/control-plane/placement/* | crates/control-plane/placement-actor/*) echo cell cell-warm cell-fault cell-burst cell-versions ;;
    crates/control-plane/*) echo cell cell-lifecycle cell-replicas cell-fault cell-migration cell-warm cell-e2b cell-versions ;;
    crates/data-plane/ingress/*) echo cell cell-e2b ;;
    crates/runtime/egress/* | crates/runtime/net/*)
      # A guest's network: its policy and restarts, a joined node, a fork and an image with a
      # workload of its own.
      echo linux-kvm linux-kvm-cloudhv native-egress native-epoch cell cell-e2b cell-lifecycle aio ;;
    crates/runtime/mounts/* | crates/runtime/mount-server/*)
      echo cell-mounts cell-migration-mounts cell-migration-toolkits cell-join cell-e2b ;;
    crates/runtime/node/src/versions/* | crates/runtime/node/src/versions.rs | crates/runtime/node/src/entry/version* \
      | crates/runtime/node/src/entry/disk_versions.rs | crates/runtime/chains/src/versions/* | crates/runtime/chains/src/versions.rs)
      # A disk's versions: on one node, and in a cell that loses a node.
      echo linux-kvm linux-kvm-cloudhv cell-versions cell-versions-cloudhv ;;
    crates/sentry/*) echo sentry sentry-cloudhv ;;
    scripts/acceptance-lib.sh | scripts/acceptance-env.sh | scripts/regression.sh) echo all ;;
    scripts/managed-cell-warm-acceptance.sh) echo cell-warm cell-join cell-mounts ;;
    scripts/managed-cell-e2b-acceptance.sh) echo cell-e2b cell-e2b-cloudhv ;;
    scripts/managed-cell-burst-acceptance.sh) echo cell-burst ;;
    scripts/managed-cell-android.sh) echo cell-android ;;
    scripts/managed-cell-fault-acceptance.sh) echo cell-fault ;;
    scripts/replica-acceptance.sh | scripts/replica-writer.py) echo cell-host-loss ;;
    scripts/*-acceptance.sh)
      local name found=""
      for name in "${REG_DRILLS[@]}"; do
        [[ "$(reg_script "${name}")" == "$1" ]] && found+=" ${name}"
      done
      echo "${found:- none}" ;;
    scripts/sentry* | scripts/bench-compare.py | scripts/verify.py | scripts/coverage.py) echo none ;;
    *) echo all ;;
  esac
}

# reg_changed <tree> <commit>: the drills to run for what changed since a commit, by the list's
# order; fails where git does not know the commit.
reg_changed() {
  local files file name picked=" "
  # The design pages, their schemas and their vectors reach no drill.
  local -a but_pages=(-- ':(top,exclude)docs')
  files="$(git -C "$1" diff --name-only "$2" "${but_pages[@]}" &&
    git -C "$1" ls-files --others --exclude-standard "${but_pages[@]}")" || return 1
  while IFS= read -r file; do
    [[ -n "${file}" ]] || continue
    picked+="$(reg_drills_of "${file}") "
  done <<< "${files}"
  for name in "${REG_DRILLS[@]}"; do
    [[ "${picked}" == *" all "* || "${picked}" == *" ${name} "* ]] && echo "${name}"
  done
  return 0
}

# reg_alone <item>: whether an item runs with nothing beside it, before the lanes: what it measures
# is the host's.
reg_alone() {
  case "$1" in linux-kvm | linux-kvm-cloudhv | cell-burst) return 0 ;; *) return 1 ;; esac
}

# reg_by_weight <base report or empty>: the drills on standard input, the longest first: by the
# seconds they took in the base, else by their nodes, else in the order given. A long drill that
# starts last keeps the host for itself while every other lane is idle.
reg_by_weight() {
  local item secs place=0
  while IFS= read -r item; do
    secs=0
    [[ -z "$1" || ! -f "$1/regression.tsv" ]] \
      || secs="$(awk -F'\t' -v item="${item}" '$1 == item && $3 ~ /^[0-9]+$/ { print $3; exit }' "$1/regression.tsv")"
    printf '%s\t%s\t%s\t%s\n' "${secs:-0}" "$(drill_planes "${item}")" "$(( place++ ))" "${item}"
  done | sort -k1,1nr -k2,2nr -k3,3n | cut -f4
}

reg_known() {
  local item
  for item in "${REG_DRILLS[@]}" ci suites; do
    [[ "${item}" == "$1" ]] && return 0
  done
  return 1
}

usage() {
  sed -n '/^# usage:/,/^#          \[--no-build\]/{s/^# \{0,1\}//;p;}' "$0" >&2
  exit 2
}
usage_error() { # <message>
  echo "regression.sh: $1" >&2
  usage
}

tree="${self_tree}"
drills=all
lanes=3
kvm_slot=auto
envd=""
e2b_python="${AGENTRUN_E2B_PYTHON:-}"
suites=0
strict=0
aio_latest=0
base_report=""
changed=""
list=0
store_postgres="${AGENTRUN_STORE_POSTGRES_URL_FILE:-}"
postgres_stop=""
postgres_start=""
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
busybox="${AGENTRUN_BUSYBOX:-}"
bwrap="${AGENTRUN_BWRAP:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
cloud_hv="${AGENTRUN_CLOUD_HYPERVISOR:-}"
cloud_hv_kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}"
report_dir=""
scratch_dir=""
images=""
mount_root="/mnt/ar-$$"
oci_cache="${AGENTRUN_OCI_CACHE:-/var/lib/agentrun/acceptance/oci}"
ci_tmpdir=""
exec_samples=""
transfer_bytes=""
handoff_stops="${AGENTRUN_HANDOFF_STOPS:-}"
android_kernel=""
android_oci=""
macos_inputs=""
pool_stock="${ACC_POOL_STOCK:-8,64}"
kernel_source_dir=""
source_file=""
no_build=0
prepare_host=0
busybox_given=0
tools_given=0
while (( $# > 0 )); do
  case "$1" in
    --tree) tree="${2:-}"; shift 2 || usage ;;
    --drills) drills="${2:-}"; shift 2 || usage ;;
    --lanes) lanes="${2:-}"; shift 2 || usage ;;
    --kvm-slot) kvm_slot="${2:-}"; shift 2 || usage ;;
    --envd) envd="${2:-}"; shift 2 || usage ;;
    --e2b-python) e2b_python="${2:-}"; shift 2 || usage ;;
    --suites) suites=1; shift ;;
    --pool-stock) pool_stock="${2:-}"; shift 2 || usage ;;
    --strict) strict=1; shift ;;
    --aio-latest) aio_latest=1; shift ;;
    --base) base_report="${2:-}"; shift 2 || usage ;;
    --changed) changed="${2:-}"; [[ -n "${changed}" ]] || usage; shift 2 || usage ;;
    --list) list=1; shift ;;
    --store-postgres) store_postgres="${2:-}"; shift 2 || usage ;;
    --postgres-stop) postgres_stop="${2:-}"; shift 2 || usage ;;
    --postgres-start) postgres_start="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; tools_given=1; shift 2 || usage ;;
    --busybox) busybox="${2:-}"; busybox_given=1; shift 2 || usage ;;
    --bwrap) bwrap="${2:-}"; shift 2 || usage ;;
    --rootfs) rootfs="${2:-}"; shift 2 || usage ;;
    --cloud-hypervisor) cloud_hv="${2:-}"; shift 2 || usage ;;
    --cloud-hypervisor-kernel) cloud_hv_kernel="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --scratch-dir) scratch_dir="${2:-}"; shift 2 || usage ;;
    --images) images="${2:-}"; shift 2 || usage ;;
    --mount-root) mount_root="${2:-}"; shift 2 || usage ;;
    --oci-cache) oci_cache="${2:-}"; shift 2 || usage ;;
    --ci-tmpdir) ci_tmpdir="${2:-}"; shift 2 || usage ;;
    --exec-samples) exec_samples="${2:-}"; shift 2 || usage ;;
    --transfer-bytes) transfer_bytes="${2:-}"; shift 2 || usage ;;
    --handoff-stops) handoff_stops="${2:-}"; shift 2 || usage ;;
    --android-kernel) android_kernel="${2:-}"; shift 2 || usage ;;
    --android-oci) android_oci="${2:-}"; shift 2 || usage ;;
    --macos-inputs) macos_inputs="${2:-}"; shift 2 || usage ;;
    --kernel-source-dir) kernel_source_dir="${2:-}"; shift 2 || usage ;;
    # Read before the library was sourced; checked here.
    --source) source_file="${AGENTRUN_ENV_FILE:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    --prepare-host) prepare_host=1; shift ;;
    -h | --help) usage ;;
    *) echo "regression.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ "${lanes}" =~ ^[1-9][0-9]*$ ]] || { echo "regression.sh: --lanes takes a positive number" >&2; usage; }
[[ "${kvm_slot}" == auto || "${kvm_slot}" =~ ^[0-9]$ ]] || { echo "regression.sh: --kvm-slot takes 0 to 9 or auto" >&2; usage; }
[[ "${pool_stock}" == shipped || "${pool_stock}" =~ ^[0-9]+,[0-9]+$ ]] \
  || { echo "regression.sh: --pool-stock takes SLOTS,DEVICES or shipped, not ${pool_stock}" >&2; usage; }
[[ -d "${tree}" ]] || { echo "regression.sh: --tree ${tree} is not a directory" >&2; usage; }
tree="$(cd "${tree}" && pwd)"

# The items, in the order they run.
selected=()
if [[ -n "${changed}" ]]; then
  [[ "${drills}" == all ]] || usage_error "--changed picks the drills: --drills cannot"
  picked="$(reg_changed "${tree}" "${changed}")" || usage_error "--changed ${changed} is no commit of ${tree}"
  while IFS= read -r item; do
    [[ -z "${item}" ]] || selected+=("${item}")
  done <<< "${picked}"
  selected+=(ci)
elif [[ "${drills}" == all ]]; then
  selected=("${REG_DRILLS[@]}" ci)
else
  IFS=, read -r -a named <<< "${drills}"
  for item in "${REG_DRILLS[@]}" ci suites; do
    for name in "${named[@]}"; do
      [[ "${name}" == "${item}" ]] && selected+=("${item}")
    done
  done
  for name in "${named[@]}"; do
    reg_known "${name}" || { echo "regression.sh: no drill ${name}" >&2; usage; }
  done
fi
if (( suites )); then
  [[ " ${selected[*]} " == *" suites "* ]] || selected+=(suites)
fi
(( ${#selected[@]} > 0 )) || usage
if (( list )); then
  for item in "${selected[@]}"; do
    case "${item}" in ci | suites) continue ;; esac
    printf '%s\t%s\n' "${item}" "$(drill_planes "${item}")"
  done
  exit 0
fi
for value in firecracker kernel rootfs probe_v4 probe_v6 dns_resolver; do
  [[ -n "${!value}" ]] || { echo "regression.sh: --${value//_/-} is required (or its AGENTRUN_ variable)" >&2; usage; }
done
# Every drill with a node asks this at its start and ends there: once is enough to say it.
for item in "${selected[@]}"; do
  case "${item}" in ci | suites | cloudhv-driver) continue ;; esac
  for value in probe_v4 probe_v6; do
    acc_reachable "${!value}" \
      || usage_error "--${value//_/-} ${!value} is not reachable from this host: no drill's node would create"
  done
  break
done
# A --tools given without --busybox is the drive this run boots: a busybox only the environment
# or a profile names does not override what the command line asked for.
busybox_set_aside=""
if (( tools_given && ! busybox_given )) && [[ -n "${busybox}" ]]; then
  busybox_set_aside="${busybox}"
  busybox=""
fi
[[ -n "${busybox}" || -n "${tools}" ]] \
  || usage_error "--busybox (the tools drive is built from the tree) or --tools is required"
[[ -z "${busybox}" || -f "${busybox}" ]] || usage_error "--busybox ${busybox} is not a file"
[[ -n "${busybox}" || -f "${tools}" ]] || usage_error "--tools ${tools} is not a file"
[[ -z "${bwrap}" || -f "${bwrap}" ]] || usage_error "--bwrap ${bwrap} is not a file"
if [[ -n "${source_file}" ]]; then
  [[ -f "${source_file}" ]] || usage_error "--source ${source_file} is not a file"
  grep -qE '^[[:space:]]*(export[[:space:]]+)?AGENTRUN_[A-Z0-9_]*=' "${source_file}" \
    || usage_error "--source ${source_file} is no profile: it holds no AGENTRUN_ KEY=value line"
fi
if [[ -n "${postgres_stop}${postgres_start}" ]]; then
  [[ -n "${store_postgres}" && -n "${postgres_stop}" && -n "${postgres_start}" ]] \
    || usage_error "--postgres-stop and --postgres-start go together, and with --store-postgres"
fi
[[ -z "${store_postgres}" || -f "${store_postgres}" ]] || usage_error "--store-postgres ${store_postgres} is not a file"
[[ -z "${exec_samples}" || "${exec_samples}" =~ ^[1-9][0-9]*$ ]] || usage_error "--exec-samples takes a positive number"
[[ -z "${transfer_bytes}" || "${transfer_bytes}" =~ ^[1-9][0-9]*$ ]] || usage_error "--transfer-bytes takes a positive number"
if [[ -n "${kernel_source_dir}" ]]; then
  [[ -d "${kernel_source_dir}" ]] || usage_error "--kernel-source-dir ${kernel_source_dir} is not a directory"
  kernel_source_dir="$(cd "${kernel_source_dir}" && pwd)"
fi
image_dirs=()
if [[ -n "${images}" ]]; then
  IFS=, read -r -a image_dirs <<< "${images}"
  (( ${#image_dirs[@]} > 0 )) || usage_error "--images names no directory"
  for dir in "${image_dirs[@]}"; do
    [[ -n "${dir}" ]] || usage_error "--images ${images} names an empty directory"
  done
fi
acc_args_checked

stamp="$(printf '%(%Y%m%d-%H%M%S)T' -1)"
[[ -n "${scratch_dir}" ]] || scratch_dir="${AGENTRUN_SCRATCH:-/var/tmp}/agentrun-regression.${stamp}.$$"
[[ -n "${report_dir}" ]] || report_dir="${scratch_dir}/report"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"
export ACC_STRICT="${strict}"
if [[ -n "${base_report}" ]]; then
  [[ -d "${base_report}" ]] || acc_die "--base names no directory: ${base_report}"
  base_report="$(cd "${base_report}" && pwd)"
fi
acc_require_host flock git curl jq tar docker
mkdir -p "${scratch_dir}/images" "${scratch_dir}/tmp" || acc_die "cannot make ${scratch_dir}"
scratch_dir="$(cd "${scratch_dir}" && pwd)"
(( ${#image_dirs[@]} > 0 )) || image_dirs=("${scratch_dir}/images")
for (( i = 0; i < ${#image_dirs[@]}; i++ )); do
  mkdir -p "${image_dirs[i]}" || acc_die "cannot make the image directory ${image_dirs[i]}"
  image_dirs[i]="$(cd "${image_dirs[i]}" && pwd)"
done
if [[ -n "${ci_tmpdir}" ]]; then
  mkdir -p "${ci_tmpdir}" || acc_die "cannot make --ci-tmpdir ${ci_tmpdir}"
  ci_tmpdir="$(cd "${ci_tmpdir}" && pwd)"
  if (( EUID == 0 )) && ! setpriv --reuid=65534 --regid=65534 --clear-groups test -x "${ci_tmpdir}"; then
    acc_die "other accounts cannot enter --ci-tmpdir ${ci_tmpdir}: each directory above it must admit them (chmod o+x)"
  fi
fi
run="${scratch_dir}/run"
# The verdicts that an earlier run left in this directory are not this run's.
rm -rf "${run}"
mkdir -p "${run}/pids" "${run}/rows" || acc_die "cannot make ${run}"
mkdir -p -m 0711 "${mount_root}" || acc_die "cannot make the mount root ${mount_root}"
chmod 0711 "${mount_root}"
(( ${#mount_root} + 4 <= 37 )) || acc_die "--mount-root ${mount_root} is too long: a drill's mount must stay within 37 bytes"
tsv="${report_dir}/regression.tsv"
printf '# name\tstatus\tseconds\tslot\tfailed\tunported\tskipped\tresult\n' > "${tsv}"

# What the items must not inherit: the deployment's own node. Each is exported empty rather than
# unset, since an item sources the library again, and its profile fills only a value that is
# unset; empty, linux-kvm runs a node of its own.
reg_drop_deployment() {
  local key
  for key in AGENTRUN_CONFIG AGENTRUN_DATA_DIR AGENTRUN_ARTIFACT_ROOT AGENTRUN_ENDPOINT \
    AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE AGENTRUN_TENANT_TOKEN_FILE; do
    export "${key}="
  done
  # A drill's own node holds the template under the name the library gives it.
  unset AGENTRUN_TEMPLATE
}
reg_drop_deployment
commit="$(git -C "${tree}" rev-parse HEAD 2>/dev/null || echo unknown)"
acc_note "regression of ${tree} at ${commit}: ${#selected[@]} item(s), report in ${report_dir}"
[[ -z "${source_file}" ]] || acc_note "the inputs default from the profile ${source_file}"
[[ -z "${busybox_set_aside}" ]] \
  || acc_note "NOTE AGENTRUN_BUSYBOX ${busybox_set_aside} is not used: --tools ${tools} was given without --busybox"
[[ -z "${transfer_bytes}" ]] \
  || acc_note "NOTE --transfer-bytes ${transfer_bytes} is not used here: this tree builds no guest transfer bench, which linux-kvm counts as unported"
[[ -z "${kernel_source_dir}" || "${tree}" != "${self_tree}" ]] \
  || acc_note "NOTE --kernel-source-dir ${kernel_source_dir} is not used here: it serves a --tree whose kernel is not built yet, and the tree under test is this one"
while IFS= read -r other; do
  [[ -z "${other}" ]] || acc_note "NOTE at start, this host also runs: ${other}"
done < <(acc_host_others)

# ----------------------------------------------------------------------------------------------
# The tree under test: whether its drills claim slots, its binaries, and for an A/B its runtime.

slots=0
grep -q 'acc_slot_claim' "${tree}/scripts/acceptance-lib.sh" 2>/dev/null && slots=1
if (( ! slots )); then
  acc_note "NOTE ${tree}'s drills claim no slot: they run one at a time on the first planes, which the runner holds"
fi
(( slots )) || lanes=1
ab=0
[[ "${tree}" == "${self_tree}" ]] || ab=1
if (( ab )); then
  # Another checkout's binaries are its own target's, never a shared one's.
  export CARGO_TARGET_DIR="${tree}/target"
fi
target_dir="$(realpath -m "${CARGO_TARGET_DIR:-${tree}/target}")"
bin="${target_dir}/release"
export AGENTRUN_ACCEPTANCE_BIN="${bin}"

# reg_packages: the packages whose binaries the drills run, those the tree has.
reg_packages() {
  local package
  for package in agentrun-daemon agentrun-cli agentrun-image-tools agentrun-cp-api agentrun-cp-store \
    agentrun-cp-admin agentrun-cp-collector agentrun-dp-ingress agentrun-bench; do
    grep -qs "^name = \"${package}\"" "${tree}"/crates/*/*/Cargo.toml && printf -- '-p\n%s\n' "${package}"
  done
}
if (( ! no_build )); then
  mapfile -t packages < <(reg_packages)
  acc_note "building ${tree}'s release binaries into ${bin}"
  (cd "${tree}" && cargo build --release "${packages[@]}") > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | paste -sd ' ' -)"
fi
[[ -x "${bin}/agentrund" ]] || acc_die "${bin}/agentrund is not built (drop --no-build)"
if (( prepare_host )); then
  "${bin}/agentrund" --setup-host > "${report_dir}/setup-host.log" 2>&1 \
    || acc_die "agentrund --setup-host failed: $(tail -2 "${report_dir}/setup-host.log" | paste -sd ' ' -)"
  acc_note "the host's accounts and the /dev/userfaultfd grant are made"
fi

# reg_ab_runtime: an A/B run against another tree gets that tree's own runtime. When its
# Firecracker source digest or its guest kernel's recipe digest differs from the names of the
# binaries given, they are rebuilt into the same install directories, so an update of the VMM is
# compared against what the base shipped with, and the resulting profile is sourced. This
# checkout's installer runs first: it fetches the crates on the host, where an older tree's would
# leave that to a container that may not reach them.
reg_ab_runtime() {
  local fc_dir kernel_dir recipe tag kernel_commit version fc_digest kernel_digest profile
  fc_dir="$(dirname "$(readlink -f "${firecracker}")")"
  kernel_dir="$(dirname "$(dirname "$(readlink -f "${kernel}")")")"
  recipe="$(basename "$(dirname "$(readlink -f "${kernel}")")")"
  tag="$(cat "${kernel}.source-tag" 2>/dev/null)" || acc_die "${kernel}.source-tag is missing: the kernel's pin cannot be read"
  kernel_commit="$(cat "${kernel}.source-commit" 2>/dev/null)" || acc_die "${kernel}.source-commit is missing"
  local -a recipe_pins=() kernel_pins=()
  # The PVM recipe has one pin, and each tree its own.
  if [[ "${recipe}" != pvm-* ]]; then
    # The tag names its line: kernel6.18-6.18.48-... is 6.18.
    version="$(sed -n 's/^kernel\([0-9]*\.[0-9]*\)-.*/\1/p' <<< "${tag}")"
    [[ -n "${version}" ]] || acc_die "${kernel}.source-tag holds ${tag}, which names no kernel line"
    recipe_pins=(--source-tag "${tag}" --source-commit "${kernel_commit}" --version "${version}")
    kernel_pins=(--kernel-version "${version}" --kernel-tag "${tag}" --kernel-commit "${kernel_commit}")
  fi
  if ! fc_digest="$("${here}/install-firecracker-build.sh" --source-dir "${tree}/upstream/firecracker" --source-digest 2>>"${report_dir}/ab-runtime.log")"; then
    acc_note "NOTE ${tree}'s Firecracker source digest cannot be computed (see ${report_dir}/ab-runtime.log): its drills get the runtime given"
    return 0
  fi
  kernel_digest="$("${tree}/scripts/guest/build-kernel.sh" --recipe "${recipe}" \
    ${recipe_pins[@]+"${recipe_pins[@]}"} --recipe-digest 2>>"${report_dir}/ab-runtime.log" | tail -1)" || kernel_digest=""
  local fc_same=0 kernel_same=0
  [[ "$(basename "$(readlink -f "${firecracker}")")" == *"-source-sha256-${fc_digest}-"* ]] && fc_same=1
  if [[ -z "${kernel_digest}" ]]; then
    acc_note "NOTE ${tree}'s kernel recipe has no digest mode: its kernel stays ${kernel}"
    kernel_same=1
  elif [[ "$(basename "$(readlink -f "${kernel}")")" == *"-recipe-sha256-${kernel_digest}-"* ]]; then
    kernel_same=1
  fi
  if (( fc_same && kernel_same )); then
    acc_note "${tree} ships the runtime given: Firecracker ${fc_digest:0:12}, kernel recipe ${kernel_digest:0:12}"
    return 0
  fi
  if [[ ! -f "${tree}/scripts/prepare-agentrun-runtime.sh" ]]; then
    acc_note "NOTE ${tree} ships another runtime but has no scripts/prepare-agentrun-runtime.sh: its drills get the runtime given"
    return 0
  fi
  acc_note "${tree} ships another runtime: building it into ${fc_dir} and ${kernel_dir}"
  firecracker="$("${here}/install-firecracker-build.sh" --source-dir "${tree}/upstream/firecracker" \
    --install-dir "${fc_dir}" 2>>"${report_dir}/ab-runtime.log")" \
    || acc_die "${tree}'s Firecracker did not build; see ${report_dir}/ab-runtime.log"
  profile="$(cd "${tree}" && bash scripts/prepare-agentrun-runtime.sh --firecracker-install-dir "${fc_dir}" \
    ${kernel_pins[@]+"${kernel_pins[@]}"} \
    --kernel-install-dir "${kernel_dir}" --runtime-dir "${scratch_dir}/runtime" \
    --tools "${tools}" --rootfs "${rootfs}" --probe-v4 "${probe_v4}" --probe-v6 "${probe_v6}" \
    --dns-resolver "${dns_resolver}" ${kernel_source_dir:+--kernel-source-dir "${kernel_source_dir}"} \
    2>>"${report_dir}/ab-runtime.log" | tail -1)"
  [[ -f "${profile}" ]] || acc_die "${tree}'s runtime profile was not made; see ${report_dir}/ab-runtime.log"
  set -a
  # shellcheck source=/dev/null
  source "${profile}"
  set +a
  reg_drop_deployment
  export AGENTRUN_RUNTIME_ENV="${profile}"
  firecracker="${AGENTRUN_FIRECRACKER}"
  kernel="${AGENTRUN_KERNEL}"
  # The tree's own Cloud Hypervisor recipe kernel, where its profile names one.
  if grep -q '^AGENTRUN_CLOUD_HYPERVISOR_KERNEL=' "${profile}"; then
    cloud_hv_kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL}"
  fi
  acc_note "${tree}'s runtime: ${firecracker} and ${kernel} (profile ${profile})"
}
(( ab )) && reg_ab_runtime

# The tree's sentry for the drive: what a node ships with carries one, and the sentry drills and
# the AIO's sentry mode boot it. Its revision is the one its kernels' switcher must have. There is
# none for another architecture, nor in an older tree.
reg_sentry_args() { # fills tool_args; status 1 where the sentry does not build
  local musl="$(uname -m)-unknown-linux-musl" built stripped revision
  [[ "$(uname -m)" == x86_64 && -f "${tree}/crates/sentry/sentry/Cargo.toml" ]] || return 0
  acc_note "building ${tree}'s sentry"
  (cd "${tree}" && CARGO_TARGET_DIR="${target_dir}" cargo build --locked --profile release-sentry \
    --target "${musl}" -p agentrun-sentry) > "${report_dir}/sentry-build.log" 2>&1 || return 1
  built="${target_dir}/${musl}/release-sentry/agentrun-sentry"
  stripped="${scratch_dir}/tools/agentrun-sentry"
  mkdir -p "${scratch_dir}/tools"
  objcopy --strip-debug "${built}" "${stripped}" 2>> "${report_dir}/sentry-build.log" || return 1
  revision="$(sed -n 's/^pub const REVISION: u32 = \([0-9]*\);$/\1/p' "${tree}/crates/sentry/aspace-sys/src/request.rs")"
  [[ -n "${revision}" ]] || { echo "the tree names no switcher revision" >> "${report_dir}/sentry-build.log"; return 1; }
  tool_args+=(--sentry "${stripped}" --sentry-revision "${revision}")
}

# The tools drive every drill boots: with --busybox, built from the tree under test (its own guest
# agent and sentry, the busybox and bwrap given), so the agent tested is the tree's; --tools is
# used only without --busybox.
tool_args=()
if [[ -n "${busybox}" ]]; then
  tool_args=(--busybox "$(readlink -f "${busybox}")")
  [[ -n "${bwrap}" ]] && tool_args+=(--bwrap "$(readlink -f "${bwrap}")")
  [[ -f "${tree}/scripts/guest/build-tools-drive.sh" ]] || acc_die "${tree} has no scripts/guest/build-tools-drive.sh to build its tools drive with"
  (( ! tools_given )) || acc_note "NOTE --tools ${tools} is not used: the tools drive is built from ${tree} with --busybox"
  reg_sentry_args || acc_die "the sentry did not build: $(tail -1 "${report_dir}/sentry-build.log")"
  tools="${scratch_dir}/tools/tools.erofs"
  mkdir -p "$(dirname "${tools}")"
  acc_note "building ${tree}'s tools drive into ${tools}"
  (cd "${tree}" && bash scripts/guest/build-tools-drive.sh --arch "$(uname -m)" --out "${tools}" "${tool_args[@]}") \
    > "${report_dir}/tools.log" 2>&1 \
    || acc_die "the tools drive did not build: $(tail -2 "${report_dir}/tools.log" | paste -sd ' ' -)"
fi
[[ -f "${tools}" ]] || acc_die "the tools drive ${tools} does not exist"

selected_has() { # <substring>: whether a selected item's name holds it
  local item
  for item in "${selected[@]}"; do
    [[ "${item}" == *"$1"* ]] && return 0
  done
  return 1
}

# Cloud Hypervisor, built once and lazily: only if a selected drill's name holds `cloudhv`, into
# Firecracker's install directory, with its temporary files on the run's own disk. If it does not
# build, every cloudhv drill is reported missing with the reason.
ch_missing=""
if selected_has cloudhv; then
  if [[ -z "${cloud_hv}" ]]; then
    source_args=()
    (( ab )) && source_args=(--source-dir "${tree}/upstream/cloud-hypervisor")
    acc_note "publishing Cloud Hypervisor from ${tree} into $(dirname "$(readlink -f "${firecracker}")")"
    cloud_hv="$(TMPDIR="${scratch_dir}/tmp" "${here}/install-cloud-hypervisor-build.sh" ${source_args[@]+"${source_args[@]}"} \
      --install-dir "$(dirname "$(readlink -f "${firecracker}")")" 2> "${report_dir}/cloud-hypervisor-build.log" | tail -1)"
    if [[ ! -x "${cloud_hv}" ]]; then
      ch_missing="Cloud Hypervisor did not build: $(tail -1 "${report_dir}/cloud-hypervisor-build.log")"
      cloud_hv=""
    fi
  fi
  if [[ -z "${ch_missing}" && -z "${cloud_hv_kernel}" ]]; then
    # The Cloud Hypervisor recipe's kernel prepare-agentrun-runtime.sh published beside the
    # Firecracker one, at the pin the Firecracker kernel names.
    ch_pins=()
    ch_tag="$(cat "${kernel}.source-tag" 2>/dev/null)"
    ch_commit="$(cat "${kernel}.source-commit" 2>/dev/null)"
    ch_line="$(sed -n 's/^kernel\([0-9]*\.[0-9]*\)-.*/\1/p' <<< "${ch_tag}")"
    [[ -n "${ch_tag}" && -n "${ch_commit}" && -n "${ch_line}" ]] \
      && ch_pins=(--source-tag "${ch_tag}" --source-commit "${ch_commit}" --version "${ch_line}")
    cloud_hv_kernel="$("${tree}/scripts/guest/build-kernel.sh" --recipe "cloud-hypervisor-$(uname -m)" \
      ${ch_pins[@]+"${ch_pins[@]}"} --out "$(dirname "$(dirname "$(readlink -f "${kernel}")")")" --no-build \
      2> "${report_dir}/cloud-hypervisor-kernel.log" | tail -1)" || cloud_hv_kernel=""
    if [[ -n "${cloud_hv_kernel}" && -f "${cloud_hv_kernel}" ]]; then
      acc_note "the cloudhv drills take the Cloud Hypervisor recipe's kernel ${cloud_hv_kernel}"
    else
      cloud_hv_kernel=""
      ch_missing="no Cloud Hypervisor kernel: none is published beside ${kernel} ($(tail -1 "${report_dir}/cloud-hypervisor-kernel.log")); prepare-agentrun-runtime.sh publishes one, or name it with --cloud-hypervisor-kernel"
    fi
  fi
  [[ -n "${ch_missing}" ]] && acc_note "NOTE every cloudhv drill fails: ${ch_missing}"
fi

# The e2b drills' tools drive: the envd binary checked against its manifest, then a drive built
# around it with the version and commit the manifest names.
e2b_skip=""
e2b_missing=""
tools_envd="${AGENTRUN_TOOLS_ENVD:-}"
if selected_has e2b; then
  if [[ -z "${e2b_python}" ]]; then
    e2b_skip="--e2b-python was not given (a Python holding the qualified SDK)"
  elif [[ -n "${tools_envd}" ]]; then
    acc_note "the e2b drills take the tools drive ${tools_envd} (AGENTRUN_TOOLS_ENVD)"
  elif [[ -z "${envd}" ]]; then
    e2b_skip="--envd was not given"
  else
    manifest="${envd}.manifest"
    [[ -f "${envd}" && -f "${manifest}" ]] || acc_die "--envd ${envd} needs its manifest ${manifest} beside it"
    manifest_value() { sed -n "s/^$1[=:] *//p" "${manifest}" | tr -d '"' | head -1; }
    [[ "$(manifest_value envd_sha256)" == "$(sha256sum "${envd}" | cut -d' ' -f1)" ]] \
      || acc_die "--envd ${envd}: its manifest's envd_sha256 is not the digest of its bytes"
    tools_envd="${scratch_dir}/tools-envd/tools.erofs"
    mkdir -p "$(dirname "${tools_envd}")"
    if ! (cd "${tree}" && bash scripts/guest/build-tools-drive.sh --arch "$(uname -m)" --out "${tools_envd}" \
      ${tool_args[@]+"${tool_args[@]}"} --envd "${envd}" --envd-version "$(manifest_value envd_version)" \
      --envd-commit "$(manifest_value envd_commit)") > "${report_dir}/tools-envd.log" 2>&1; then
      e2b_skip=""
      tools_envd=""
      e2b_missing="the e2b tools drive did not build: $(tail -1 "${report_dir}/tools-envd.log")"
    fi
  fi
fi
[[ -z "${e2b_python}" ]] || export AGENTRUN_E2B_PYTHON="${e2b_python}"

# The OCI layouts, saved once per host. docker's containerd store saves an attestation manifest
# beside the image, which the drills' readers would take for a second image, so every index entry
# annotated io.containerd.manifest.subject is dropped; a layout must hold exactly one image.
declare -A oci_missing=()
case "$(uname -m)" in x86_64) docker_arch=amd64 ;; aarch64) docker_arch=arm64 ;; *) docker_arch="$(uname -m)" ;; esac
aio_image="${AGENTRUN_AIO_IMAGE:-${REG_AIO_IMAGE}}"
aio_release="${aio_image##*:}"
[[ "${aio_image}" == *:* ]] || aio_release=latest
reg_oci_save() { # <name> <image>
  local name="$1" image="$2" dir="${oci_cache}/$1" work
  [[ -f "${dir}/index.json" && -f "${dir}/oci-layout" ]] && return 0
  mkdir -p "${oci_cache}" || { oci_missing["${name}"]="cannot make ${oci_cache}"; return 1; }
  (
    flock 9
    [[ -f "${dir}/index.json" && -f "${dir}/oci-layout" ]] && exit 0
    docker image inspect "${image}" > /dev/null 2>&1 || docker pull --platform "linux/${docker_arch}" "${image}" || exit 1
    work="$(mktemp -d "${oci_cache}/.save.XXXXXX")" || exit 1
    trap 'rm -rf "${work}"' EXIT
    docker save --platform "linux/${docker_arch}" -o "${work}/image.tar" "${image}" || exit 1
    mkdir "${work}/layout" && tar -xf "${work}/image.tar" -C "${work}/layout" || exit 1
    [[ -f "${work}/layout/oci-layout" ]] || { echo "docker saved no OCI layout" >&2; exit 1; }
    python3 -I - "${work}/layout/index.json" <<'PY' || exit 1
import json, sys
path = sys.argv[1]
index = json.load(open(path, encoding="utf-8"))
kept = [m for m in index.get("manifests", [])
        if "io.containerd.manifest.subject" not in (m.get("annotations") or {})]
if len(kept) != 1:
    sys.exit(f"the layout holds {len(kept)} images, not one")
index["manifests"] = kept
with open(path, "w", encoding="utf-8") as out:
    json.dump(index, out)
PY
    mv "${work}/layout" "${dir}"
  ) 9> "${oci_cache}/.lock" >> "${report_dir}/oci-layouts.log" 2>&1 \
    || { oci_missing["${name}"]="the OCI layout of ${image} was not saved; see ${report_dir}/oci-layouts.log"; return 1; }
}
if (( aio_latest )) && selected_has aio; then
  # The release of today by its digest: the cache of layouts would hand out the first one it saved.
  docker pull -q --platform "linux/${docker_arch}" "${REG_AIO_IMAGE%%@*}:latest" >> "${report_dir}/oci-layouts.log" 2>&1 \
    && aio_image="$(docker image inspect --format '{{index .RepoDigests 0}}' "${REG_AIO_IMAGE%%@*}:latest")" \
    || acc_die "the newest AIO image was not pulled; see ${report_dir}/oci-layouts.log"
  aio_release="${aio_image##*:}"
  acc_note "the AIO image is ${aio_image}"
fi
if selected_has template || selected_has aio; then
  for pair in "${REG_OCI_IMAGES[@]}"; do
    reg_oci_save "${pair%%=*}" "${pair#*=}"
  done
  selected_has aio && reg_oci_save "aio-${aio_release}" "${aio_image}"
fi

# ----------------------------------------------------------------------------------------------
# One item: its command line, its run and its verdict.

# reg_argv <drill> <image> <mount> <report>: the drill's command line into REG_ARGV.
reg_argv() {
  local name="$1" image="$2" mount="$3" report="$4" script
  script="${tree}/$(reg_script "${name}")"
  local -a fx=(--firecracker "${firecracker}" --kernel "${kernel}")
  local -a probes=(--probe-v4 "${probe_v4}" --probe-v6 "${probe_v6}" --dns-resolver "${dns_resolver}")
  local -a place=(--no-build --image "${image}" --mount "${mount}" --report-dir "${report}")
  local -a base=(--tools "${tools}" --rootfs "${rootfs}" "${fx[@]}" "${probes[@]}" "${place[@]}")
  local -a ch=(--cloud-hv "${cloud_hv}" --cloud-hv-kernel "${cloud_hv_kernel}")
  REG_ARGV=(bash "${script}")
  case "${name}" in
    linux-kvm) REG_ARGV+=("${base[@]}") ;;
    linux-kvm-cloudhv) REG_ARGV+=("${base[@]}" --cloud-hypervisor "${cloud_hv}" --cloud-hypervisor-kernel "${cloud_hv_kernel}") ;;
    paged-device | hydration-device) REG_ARGV+=("${base[@]}" --memory-backend device) ;;
    paged-flat) REG_ARGV+=("${base[@]}" --memory-backend device --layered) ;;
    paged-device-cloudhv) REG_ARGV+=("${base[@]}" --memory-backend device "${ch[@]}") ;;
    paged-flat-cloudhv) REG_ARGV+=("${base[@]}" --memory-backend device --layered "${ch[@]}") ;;
    hydration-remote) REG_ARGV+=("${base[@]}" --memory-backend device --rootfs-source remote) ;;
    capture-trim-served) REG_ARGV+=("${base[@]}" --served) ;;
    sentry-cloudhv)
      REG_ARGV+=(--tools "${tools}" --rootfs "${rootfs}" --cloud-hypervisor "${cloud_hv}" --kernel "${cloud_hv_kernel}"
        "${probes[@]}" "${place[@]}") ;;
    # Both boot the run's one tools drive, as every other drill does: a drive each built for itself
    # would fetch its sources again, and a fetch that fails would end the drill before its first step.
    cloudhv)
      REG_ARGV+=(--tools "${tools}" --cloud-hypervisor "${cloud_hv}" --kernel "${cloud_hv_kernel}" --rootfs "${rootfs}"
        "${probes[@]}" "${place[@]}") ;;
    cloudhv-served)
      REG_ARGV+=(--tools "${tools}" --cloud-hypervisor "${cloud_hv}" --kernel "${cloud_hv_kernel}" --rootfs "${rootfs}"
        "${probes[@]}" "${place[@]}" --served-root) ;;
    cloudhv-driver)
      REG_ARGV+=(--cloud-hypervisor "${cloud_hv}" --kernel "${cloud_hv_kernel}" --image "${image}" --mount "${mount}"
        --report-dir "${report}") ;;
    overlay-template) REG_ARGV+=(--tools "${tools}" --oci "${oci_cache}/ubuntu" "${fx[@]}" "${probes[@]}" "${place[@]}") ;;
    oci-template)
      REG_ARGV+=(--tools "${tools}" --oci "debian=${oci_cache}/debian" --oci "alpine=${oci_cache}/alpine"
        --oci "python=${oci_cache}/python" --check "python=python3 -c 'print(6*7)'" "${fx[@]}" "${probes[@]}" "${place[@]}") ;;
    managed-template) REG_ARGV+=("${base[@]}" --oci "${oci_cache}/alpine") ;;
    aio) REG_ARGV+=(--tools "${tools}" --oci "${oci_cache}/aio-${aio_release}" "${fx[@]}" "${probes[@]}" "${place[@]}") ;;
    cell) REG_ARGV+=("${base[@]}") ;;
    cell-collection) REG_ARGV+=("${base[@]}" --collection) ;;
    cell-warm) REG_ARGV+=("${base[@]}" --warm) ;;
    cell-join) REG_ARGV+=("${base[@]}" --warm --toolkits --join-warmed) ;;
    cell-migration)
      REG_ARGV+=("${base[@]}" --migration --deepest-chain --pushed-template)
      [[ -z "${handoff_stops}" ]] || REG_ARGV+=(--handoff-stops "${handoff_stops}" --size 48G) ;;
    cell-migration-s3) REG_ARGV+=("${base[@]}" --migration --pushed-template --s3-origin) ;;
    # No rounds before the stop, which then seals everything and joins no runs.
    cell-migration-held) REG_ARGV=(env ACC_MIGRATION_ROUNDS=0 bash "${script}" "${base[@]}" --migration) ;;
    cell-migration-mounts) REG_ARGV+=("${base[@]}" --migration --live-mounts) ;;
    cell-migration-toolkits) REG_ARGV+=("${base[@]}" --migration --toolkits) ;;
    # The warm drill's takes bind slots to live mounts of a store in a container.
    cell-mounts) REG_ARGV+=("${base[@]}" --warm --live-mounts) ;;
    cell-e2b) REG_ARGV+=("${base[@]}" --tools-envd "${tools_envd}" --e2b --live-mounts) ;;
    cell-cloudhv) REG_ARGV+=("${base[@]}" "${ch[@]}") ;;
    cell-host-loss) REG_ARGV+=("${base[@]}" --nodes 3 --host-loss) ;;
    cell-lifecycle) REG_ARGV+=("${base[@]}" --nodes 2 --lifecycle-drills) ;;
    cell-fault) REG_ARGV+=("${base[@]}" --nodes 2 --fault) ;;
    cell-replicas) REG_ARGV+=("${base[@]}" --replicas) ;;
    cell-burst) REG_ARGV+=("${base[@]}" --burst) ;;
    cell-renewals) REG_ARGV+=("${base[@]}" --nodes 2 --tls --renewals 900) ;;
    cell-versions) REG_ARGV+=("${base[@]}" --nodes 2 --disk-versions) ;;
    android)
      REG_ARGV+=(--tools "${tools}" --firecracker "${firecracker}" --kernel "${android_kernel}"
        --oci "android=${android_oci}" "${probes[@]}" "${place[@]}") ;;
    cell-android)
      REG_ARGV+=("${base[@]}" --nodes 2 --android-kernel "${android_kernel}" --android-oci "${android_oci}") ;;
    macos)
      REG_ARGV+=(--disk "${macos_inputs}/disk.raw" --runtime "${macos_inputs}/runtime.json"
        --firmware "${macos_inputs}/firmware.fd" --agent-disk "${macos_inputs}/agent-disk.img"
        --cloud-hypervisor "${cloud_hv}" --kernel "${cloud_hv_kernel}" "${probes[@]}" "${place[@]}") ;;
    cell-versions-cloudhv) REG_ARGV+=("${base[@]}" --nodes 2 --disk-versions "${ch[@]}") ;;
    cell-postgres) REG_ARGV+=("${base[@]}" --nodes 2 --store-postgres "${store_postgres}" --store-replicas) ;;
    cell-store)
      REG_ARGV+=("${base[@]}" --nodes 2 --store-postgres "${store_postgres}" --store-replicas --store-drill
        --postgres-stop "${postgres_stop}" --postgres-start "${postgres_start}") ;;
    cell-migration-cloudhv) REG_ARGV+=("${base[@]}" --migration --deepest-chain --pushed-template "${ch[@]}") ;;
    cell-e2b-cloudhv) REG_ARGV+=("${base[@]}" --tools-envd "${tools_envd}" --e2b "${ch[@]}") ;;
    *) REG_ARGV+=("${base[@]}") ;;
  esac
}

# reg_missing <drill>: why a drill cannot run with what this run has (status 0 and the reason),
# with a SKIP/FAIL verdict word first.
reg_missing() {
  local name="$1"
  if [[ "${name}" == *cloudhv* && -n "${ch_missing}" ]]; then echo "FAIL missing: ${ch_missing}"; return 0; fi
  if [[ "${name}" == *e2b* ]]; then
    [[ -n "${e2b_missing}" ]] && { echo "FAIL missing: ${e2b_missing}"; return 0; }
    [[ -n "${e2b_skip}" ]] && { echo "SKIP ${e2b_skip}"; return 0; }
    # The SDK dials a sandbox's name on 443 and on no other port.
    if [[ -n "$(ss -Hltn 'sport = :443')" ]]; then
      echo "SKIP another program of this host listens on port 443, which the drill's TLS front takes"
      return 0
    fi
  fi
  if [[ "${name}" == paged-*-cloudhv ]] && (( $(wc -l < /proc/swaps) > 1 )); then
    echo "SKIP this host has active swap (/proc/swaps), and a capture that scans anonymous pages is refused beside any"
    return 0
  fi
  case "${name}" in
    android | cell-android)
      [[ -n "${android_kernel}" && -n "${android_oci}" ]] \
        || { echo "SKIP not run: images missing (--android-kernel and --android-oci were not given)"; return 0; } ;;
    macos)
      [[ -n "${macos_inputs}" ]] || { echo "SKIP not run: images missing (--macos-inputs was not given)"; return 0; }
      [[ -z "${ch_missing}" ]] || { echo "FAIL missing: ${ch_missing}"; return 0; } ;;
    cell-postgres | cell-store)
      [[ -n "${store_postgres}" ]] || { echo "SKIP --store-postgres was not given (a file with the URL of a PostgreSQL)"; return 0; } ;;
  esac
  if [[ "${name}" == cell-store && -z "${postgres_stop}" ]]; then
    echo "SKIP --postgres-stop and --postgres-start were not given"
    return 0
  fi
  local layout
  case "${name}" in
    overlay-template) layout=ubuntu ;; managed-template) layout=alpine ;; aio) layout="aio-${aio_release}" ;;
    oci-template) for layout in debian alpine python; do
        [[ -n "${oci_missing[${layout}]:-}" ]] && { echo "FAIL missing: ${oci_missing[${layout}]}"; return 0; }
      done; layout="" ;;
    *) layout="" ;;
  esac
  if [[ -n "${layout}" && -n "${oci_missing[${layout}]:-}" ]]; then echo "FAIL missing: ${oci_missing[${layout}]}"; return 0; fi
  return 1
}

# reg_record <item> <PASS|PARTIAL|FAIL|SKIP> <seconds> <slot> <result> [<failed> <unported>
# <skipped>]: a row and a summary line; `-` where the item counts no steps.
reg_record() {
  local item="$1" status="$2" secs="$3" slot="$4" result="$5" row
  result="${result//$'\t'/ }"
  printf -v row '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s' "${item}" "${status}" "${secs}" "${slot}" \
    "${6:--}" "${7:--}" "${8:--}" "${result}"
  printf '%s\n' "${row}" > "${run}/rows/${item}"
  (
    flock 8
    printf '%s\n' "${row}" >> "${tsv}"
    case "${status}" in
      PASS) acc_pass "${item} (${secs} s, slot ${slot}): ${result}" ;;
      FAIL) acc_fail "${item} (${secs} s, slot ${slot}): ${result}" ;;
      PARTIAL) acc_note "PARTIAL ${item} (${secs} s, slot ${slot}): ${result}" ;;
      *) acc_note "SKIP ${item}: ${result}" ;;
    esac
  ) 8> "${run}/record.lock"
}

# reg_slot_of <log>: the plane a drill claimed, as its log names it.
reg_slot_of() {
  local slot
  # The first: -m1 stops at the first line, which can name several planes.
  slot="$(grep -m1 -oE '(ACC_SLOT=|[Ss]lot |[Pp]lanes? )[0-9]+' "$1" 2>/dev/null | head -n 1 \
    | grep -oE '[0-9]+$')"
  echo "${slot:-auto}"
}

# reg_verdict <item> <status> <log>: the item's verdict and result into REG_STATUS and REG_RESULT,
# its counts into ACC_RESULT_FAILED, ACC_RESULT_UNPORTED and ACC_RESULT_SKIPPED.
reg_verdict() {
  local item="$1" status="$2" log="$3" other
  acc_read_result "${log}" || ACC_RESULT="no RESULT line (exit ${status})"
  REG_RESULT="${ACC_RESULT}"
  REG_STATUS="$(acc_item_status "${status}")"
  if [[ -f "${run}/terminated" ]] && (( status != 0 )); then
    REG_RESULT="terminated: ${REG_RESULT}"
  # A baseline missed beside someone else is not silently accepted, and one that was met is not
  # called missed.
  elif (( status == 0 )) && [[ "${item}" == linux-kvm* ]] \
    && grep -q 'WARN not alone on this host at end' "${log}" \
    && grep -qE 'WARN the .* level is past its baseline' "${log}"; then
    other="$(grep -m1 -oE 'WARN not alone on this host at end.*' "${log}" | sed -E 's/^WARN not alone on this host at end[:; ]*//')"
    REG_RESULT="baseline missed beside another node at end (warning): ${other:-unnamed}"
  fi
}

# reg_default_priority: the prefix, into REG_PRIORITY, that runs a command at the scheduler's own
# priority, SCHED_OTHER at nice 0, whatever the runner itself was started at.
reg_default_priority() {
  local nice
  REG_PRIORITY=()
  nice="$(ps -o ni= -p $$ 2>/dev/null | tr -d ' ')"
  command -v chrt > /dev/null 2>&1 && REG_PRIORITY=(chrt --other 0)
  if [[ "${nice}" =~ ^-?[0-9]+$ ]] && (( nice != 0 )); then
    REG_PRIORITY+=(nice -n "$(( -nice ))")
  fi
}

# reg_wait_status <pid>: waits for a child through any trapped signal; returns its exit status.
reg_wait_status() {
  local pid="$1" status=0 again
  while :; do
    wait "${pid}" 2>/dev/null
    status=$?
    kill -0 "${pid}" 2>/dev/null || break
  done
  if (( status > 128 )); then
    wait "${pid}" 2>/dev/null
    again=$?
    (( again == 127 )) || status=${again}
  fi
  return "${status}"
}

# reg_image_dir <item>: the directory of an item's scratch image: the image directories taken in
# turn, by the item's place in the run, so drills at once spread over the disks given.
reg_image_dir() {
  local i
  for (( i = 0; i < ${#selected[@]}; i++ )); do
    [[ "${selected[i]}" == "$1" ]] && break
  done
  echo "${image_dirs[i % ${#image_dirs[@]}]}"
}

# reg_run_item <item> <slot>: one item, start to verdict. <slot> is 0-9, auto, or - for none.
reg_run_item() {
  local item="$1" slot="$2" started log status=0 pid
  started="$(acc_now_ms)"
  log="${report_dir}/${item}.log"
  local script
  script="$(reg_script "${item}")"
  if [[ ! -f "${tree}/${script}" ]]; then
    reg_record "${item}" FAIL 0 "${slot}" "${script} is not in this tree"
    return 0
  fi
  local missing
  if missing="$(reg_missing "${item}")"; then
    reg_record "${item}" "${missing%% *}" 0 "${slot}" "${missing#* }"
    return 0
  fi
  local image mount="${mount_root}/$(reg_tag "${item}")"
  image="$(reg_image_dir "${item}")/${item}.img"
  local drill_report="${report_dir}/${item}"
  case "${item}" in
    ci)
      REG_ARGV=(bash "${tree}/${script}" --tree "${tree}" --out "${report_dir}/ci")
      # The upstream VMM tests make TAP devices, and ci.sh runs beside drills that hold native
      # planes: they are left out by name, which ci.sh reports as a skip.
      grep -qs -- '--with LIST' "${tree}/${script}" && REG_ARGV+=(--skip verify:upstream-tests)
      ;;
    suites) REG_ARGV=(bash "${tree}/${script}" --tree "${tree}" --out "${report_dir}/suites") ;;
    *)
      mkdir -p "${drill_report}"
      reg_argv "${item}" "${image}" "${mount}" "${drill_report}"
      ;;
  esac
  local -a env_args=(env)
  [[ "${item}" == ci || "${item}" == suites ]] || env_args+=("ACC_POOL_STOCK=${pool_stock}")
  [[ "${slot}" != - ]] && env_args+=("ACC_SLOT=${slot}")
  [[ "${item}" == linux-kvm* ]] && env_args+=("AGENTRUN_COMMIT=${commit}")
  [[ "${item}" == linux-kvm* && -n "${exec_samples}" ]] && env_args+=("AGENTRUN_EXEC_SAMPLES=${exec_samples}")
  [[ "${item}" == ci && -n "${ci_tmpdir}" ]] && env_args+=("TMPDIR=${ci_tmpdir}")
  local planes
  planes="$(drill_planes "${item}")"
  # Each item is exec'd, so the pid recorded is the item's own and a SIGTERM reaches its teardown.
  if [[ "${item}" == ci ]]; then
    reg_default_priority
    (cd "${tree}" && exec ${REG_PRIORITY[@]+"${REG_PRIORITY[@]}"} "${env_args[@]}" "${REG_ARGV[@]}") > "${log}" 2>&1 &
  elif (( ! slots )) && [[ "${item}" != suites ]] && (( planes > 0 )); then
    # The tree's drills claim no slot: the runner holds the first planes while the drill runs,
    # and passes a SIGTERM on to it.
    (
      export ACC_SLOT=0
      acc_slot_claim "${planes}"
      cd "${tree}" || exit 2
      "${env_args[@]}" "${REG_ARGV[@]}" &
      child=$!
      trap 'kill -TERM "${child}" 2>/dev/null' TERM INT HUP
      reg_wait_status "${child}"
    ) > "${log}" 2>&1 &
  else
    (cd "${tree}" && exec "${env_args[@]}" "${REG_ARGV[@]}") > "${log}" 2>&1 &
  fi
  pid=$!
  echo "${pid}" > "${run}/pids/${item}"
  reg_wait_status "${pid}"
  status=$?
  rm -f "${run}/pids/${item}"
  local secs=$(( ($(acc_now_ms) - started + 500) / 1000 ))
  reg_verdict "${item}" "${status}" "${log}"
  # The drill's teardown must have taken its scratch away; a mount left behind fails it.
  if [[ "${item}" != ci && "${item}" != suites ]] && findmnt -rn "${mount}" > /dev/null 2>&1; then
    REG_STATUS=FAIL
    local node_log
    for node_log in "${drill_report}"/node*.log; do
      [[ -f "${node_log}" ]] || continue
      acc_cgroup_tree_destroy "${node_log}"
      acc_native_net_destroy "${node_log}"
    done
    if umount "${mount}" 2>/dev/null; then
      REG_RESULT="its teardown left ${mount} mounted; ${REG_RESULT}"
    else
      REG_RESULT="its teardown left ${mount} mounted and busy; ${REG_RESULT}"
    fi
  fi
  if ! findmnt -rn "${mount}" > /dev/null 2>&1; then
    rmdir "${mount}" 2>/dev/null
    rm -f "${image}"
  fi
  [[ "${slot}" == auto ]] && slot="$(reg_slot_of "${log}")"
  (( ! slots )) && [[ "${item}" != ci && "${item}" != suites ]] && slot=0
  reg_record "${item}" "${REG_STATUS}" "${secs}" "${slot}" "${REG_RESULT}" \
    "${ACC_RESULT_FAILED}" "${ACC_RESULT_UNPORTED}" "${ACC_RESULT_SKIPPED}"
}

# A run that is terminated records its items as such and sends SIGTERM to each drill it waits on;
# each drill's own teardown runs.
reg_terminate() {
  touch "${run}/terminated"
  local file
  for file in "${run}"/pids/*; do
    [[ -f "${file}" ]] && kill -TERM "$(cat "${file}")" 2>/dev/null
  done
  acc_note "NOTE terminated: each running drill was sent SIGTERM"
}
trap reg_terminate INT TERM HUP

# reg_lane <n>: a worker that takes the next drill off the one queue until it is empty.
reg_lane() {
  trap 'touch "${run}/terminated"' INT TERM HUP
  local item
  while [[ ! -f "${run}/terminated" ]]; do
    # The lock opens inside the substitution: an assignment's own redirection comes after it.
    item="$(
      exec 7> "${run}/queue.lock"
      flock 7
      head -1 "${run}/queue"
      sed -i 1d "${run}/queue"
    )"
    [[ -n "${item}" ]] || break
    if (( slots )); then
      reg_run_item "${item}" auto
    else
      reg_run_item "${item}" 0
    fi
  done
}

reg_wait() { # <pid...>: waits for each, through signals
  local pid
  for pid in "$@"; do
    reg_wait_status "${pid}"
  done
}

# ----------------------------------------------------------------------------------------------
# The phases.

# The host's ublk devices before the first item: what is new after the last one is this run's.
acc_ublk_devices > "${run}/ublk-before.tsv"
began_s="$(date +%s)"

# First, alone: the authoritative single-node populations, and the burst.
for item in "${selected[@]}"; do
  reg_alone "${item}" || continue
  [[ -f "${run}/terminated" ]] && break
  alone_slot=auto
  [[ "${item}" == linux-kvm* ]] && alone_slot="${kvm_slot}"
  (( slots )) || alone_slot=0
  acc_note "running ${item} alone (slot ${alone_slot})"
  reg_run_item "${item}" "${alone_slot}"
done

# Then every other drill in lanes, with ci.sh beside them.
for item in "${selected[@]}"; do
  case "${item}" in ci | suites) continue ;; esac
  reg_alone "${item}" || printf '%s\n' "${item}"
done | reg_by_weight "${base_report}" > "${run}/queue"
workers=()
if [[ ! -f "${run}/terminated" ]]; then
  if [[ " ${selected[*]} " == *" ci "* ]]; then
    reg_run_item ci - &
    workers+=($!)
  fi
  queued="$(wc -l < "${run}/queue")"
  if (( queued > 0 )); then
    acc_note "running ${queued} drill(s) in ${lanes} lane(s), each node with a stock of ${pool_stock}"
    for (( lane = 1; lane <= lanes; lane++ )); do
      reg_lane "${lane}" &
      workers+=($!)
    done
  fi
  reg_wait "${workers[@]+"${workers[@]}"}"
fi

# Last, alone: the privileged suites.
if [[ " ${selected[*]} " == *" suites "* ]]; then
  if [[ -f "${run}/terminated" ]]; then
    reg_record suites FAIL 0 - "terminated before it ran"
  else
    while IFS= read -r other; do
      [[ -z "${other}" ]] || acc_note "NOTE before the suites, this host also runs: ${other}"
    done < <(acc_host_others)
    reg_run_item suites -
  fi
elif (( suites == 0 )) && [[ "${drills}" == all ]]; then
  reg_record suites SKIP 0 - "not asked for (--suites)"
fi

# A device that a killed process served outlives it, and holds the memory of its queues until the
# host starts again. No item runs any more, so one that nobody holds is left behind.
acc_ublk_devices > "${report_dir}/ublk-after.tsv"
left_devices="$(acc_ublk_left "${run}/ublk-before.tsv" "${began_s}" "${report_dir}/ublk-after.tsv" 2>/dev/null | tr '\n' ' ')"
if [[ -n "${left_devices}" ]]; then
  reg_record devices FAIL 0 - "the host keeps ublk devices that this run made: ${left_devices}(ublk-after.tsv)"
else
  reg_record devices PASS 0 - "no ublk device of this run is left on the host"
fi

# An item a termination kept from running is a failed one, not a missing row.
for item in "${selected[@]}"; do
  [[ -f "${run}/rows/${item}" ]] || reg_record "${item}" FAIL 0 - "terminated before it ran"
done

# The verdict table, in the order of the list, and the RESULT line.
{
  printf '# name\tstatus\tseconds\tslot\tfailed\tunported\tskipped\tresult\n'
  for item in "${REG_DRILLS[@]}" ci suites devices; do
    [[ -f "${run}/rows/${item}" ]] && cat "${run}/rows/${item}"
  done
} > "${tsv}.tmp" && mv "${tsv}.tmp" "${tsv}"
total=0
skipped=0
failed_items=()
partial_items=()
while IFS=$'\t' read -r name status _; do
  [[ "${name}" == "#"* ]] && continue
  total=$(( total + 1 ))
  case "${status}" in
    FAIL) failed_items+=("${name}") ;;
    PARTIAL) partial_items+=("${name}") ;;
    SKIP) skipped=$(( skipped + 1 )) ;;
  esac
done < "${tsv}"
# What fails here and did not fail in the base is the regression; the counts are not.
if [[ -n "${base_report}" ]]; then
  for item in "${selected[@]}"; do
    if [[ ! -f "${base_report}/${item}.log" ]]; then
      acc_note "NOTE ${item}: not in the base, nothing to compare with"
      continue
    fi
    while IFS= read -r step; do
      acc_note "NEW FAILURE ${item}: ${step}"
    done < <(acc_new_failures "${report_dir}/${item}.log" "${base_report}/${item}.log")
  done
fi
rm -rf "${run}/pids"
rmdir "${mount_root}" 2>/dev/null
word=passed
(( ${#failed_items[@]} > 0 )) && word=failed
line="RESULT regression ${word}: ${total} item(s), ${#failed_items[@]} failed${failed_items[*]:+ (${failed_items[*]})}"
line+=", ${#partial_items[@]} partial${partial_items[*]:+ (${partial_items[*]})}, ${skipped} skipped"
acc_note "${line}; report in ${report_dir}"
[[ "${word}" == passed ]]

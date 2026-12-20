#!/usr/bin/env bash
# Several cold-cell runs as one unattended batch, against one build.
#
#   scripts/origin-population-batch.sh --report-dir DIR --scratch PREFIX
#       --run 'NAME ARGS' [--run 'NAME ARGS'...] [-- COMMON...]
#
# A cell can only vary what a node can vary while it runs; what the consumer's own configuration
# states (the plan it plays back, whether the playback installs, how wide a fault reads) a node
# reads once, at its start. A question about any of those takes more than one run, and the
# answer is worth something only if nothing else moved between them. So the arguments every run
# shares are given once, after --, each run's own in its --run, and the runs go in order against
# one build: the first builds, every run after it is given --no-build.
#
# DIR must be absent or empty, so the table holds this batch's runs alone. Run N (from 1) makes
# its scratch image PREFIX-NAME.img, mounts it at PREFIX-N and reports to DIR/NAME/. The mount
# must leave a node's deepest unix socket within 107 bytes, which origin-populations.sh holds to
# 14 bytes of mount: a prefix too long for the last run's mount is refused before the first run
# starts. One table, DIR/populations.tsv, is written over every run, its first column the run's
# name. Progress is appended to DIR/progress.log as each run ends, so a batch that outlives its
# terminal can still be read. Exit 0 when every run passed, 1 when any failed, 2 on a usage error.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2

usage() {
  sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}
refuse() {
  echo "origin-population-batch: $*" >&2
  exit 2
}

# The longest mount origin-populations.sh takes: its deepest pager socket under the mount would
# pass a unix socket path's 107 bytes past it.
MOUNT_MAX=14

report_dir=""
prefix=""
runs=()
common=()
while (( $# > 0 )); do
  case "$1" in
    --report-dir) (( $# >= 2 )) || usage; report_dir="${2%/}"; shift 2 ;;
    --scratch) (( $# >= 2 )) || usage; prefix="$2"; shift 2 ;;
    --run) (( $# >= 2 )) || usage; runs+=("$2"); shift 2 ;;
    --) shift; common=("$@"); break ;;
    -h|--help) usage ;;
    *) echo "origin-population-batch: unknown argument $1 (the runs' shared arguments follow --)" >&2; usage ;;
  esac
done
[[ -n "${report_dir}" ]] || { echo "origin-population-batch: --report-dir is required" >&2; usage; }
[[ -n "${prefix}" ]] || { echo "origin-population-batch: --scratch is required" >&2; usage; }
(( ${#runs[@]} > 0 )) || { echo "origin-population-batch: no --run given" >&2; usage; }
[[ "${prefix}" == /* ]] || refuse "--scratch ${prefix} is no absolute path"
for word in "${common[@]}"; do
  case "${word}" in
    --image|--image=*|--mount|--mount=*|--report-dir|--report-dir=*|--no-build)
      refuse "${word%%=*} is the batch's to give each run" ;;
  esac
done

# Each run's name and own arguments; a name may end in a colon ('NAME: ARGS').
names=()
owns=()
for run in "${runs[@]}"; do
  read -r name rest <<< "${run}"
  name="${name%:}"
  [[ "${name}" =~ ^[A-Za-z0-9._-]+$ ]] || refuse "--run '${run}': its name is not of [A-Za-z0-9._-]"
  for seen in "${names[@]}"; do
    [[ "${seen}" != "${name}" ]] || refuse "the run name ${name} is given twice"
  done
  read -r -a own <<< "${rest:-}"
  for word in "${own[@]}"; do
    case "${word}" in
      --image|--image=*|--mount|--mount=*|--report-dir|--report-dir=*|--no-build)
        refuse "--run ${name}: ${word%%=*} is the batch's to give each run" ;;
    esac
  done
  names+=("${name}")
  owns+=("${rest:-}")
done
# Every run's mount, the last the longest, before any run starts.
last="${prefix}-${#runs[@]}"
(( ${#last} <= MOUNT_MAX )) \
  || refuse "--scratch ${prefix}: the mount ${last} is ${#last} bytes; a mount takes at most ${MOUNT_MAX}, or a node's deepest unix socket under it passes 107 bytes"
for (( n = 1; n <= ${#runs[@]}; n++ )); do
  [[ ! -e "${prefix}-${names[n - 1]}.img" ]] || refuse "${prefix}-${names[n - 1]}.img exists: each run makes its own image"
  [[ ! -e "${prefix}-${n}" ]] || refuse "${prefix}-${n} exists: each run makes its own mount"
done

# An earlier batch's runs would be read into this batch's table.
if [[ -e "${report_dir}" ]]; then
  [[ -d "${report_dir}" ]] || refuse "--report-dir ${report_dir} is not a directory"
  [[ -z "$(ls -A "${report_dir}")" ]] || refuse "--report-dir ${report_dir} is not empty: a batch reports into a directory of its own"
fi
mkdir -p "${report_dir}" || exit 2
progress="${report_dir}/progress.log"
note() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" | tee -a "${progress}"; }

note "batch of ${#runs[@]} run(s); shared: ${common[*]:-(none)}"
failed=0
for (( n = 0; n < ${#runs[@]}; n++ )); do
  name="${names[n]}"
  own=()
  read -r -a own <<< "${owns[n]}"
  dir="${report_dir}/${name}"
  mkdir -p "${dir}"
  args=(--image "${prefix}-${name}.img" --mount "${prefix}-$(( n + 1 ))" --report-dir "${dir}")
  (( n > 0 )) && args+=(--no-build)
  note "run $(( n + 1 )) ${name}: starts (${own[*]:-no arguments of its own})"
  scripts/origin-populations.sh "${common[@]}" "${own[@]}" "${args[@]}" > "${dir}/run.log" 2>&1
  status=$?
  rows=0
  [[ -f "${dir}/populations.tsv" ]] && rows=$(( $(wc -l < "${dir}/populations.tsv") - 1 ))
  (( rows < 0 )) && rows=0
  result="$(grep -E 'RESULT' "${dir}/run.log" | tail -1 | sed -E 's/^.*RESULT //')"
  note "run $(( n + 1 )) ${name}: exit ${status}, ${rows} cell(s); ${result:-no result line}; report ${dir}"
  if (( status != 0 )); then
    failed=$(( failed + 1 ))
    # A run that could not build leaves the batch without a build the others could share.
    if (( n == 0 )) && grep -q 'release build failed' "${dir}/run.log"; then
      note "the first run's build failed; the batch stops"
      break
    fi
  fi
done

# One table over every run: the run's name, then each cell's row.
table="${report_dir}/populations.tsv"
: > "${table}"
header=""
for (( n = 0; n < ${#runs[@]}; n++ )); do
  file="${report_dir}/${names[n]}/populations.tsv"
  [[ -s "${file}" ]] || continue
  if [[ -z "${header}" ]]; then
    header="$(head -1 "${file}")"
    printf 'run\t%s\n' "${header}" > "${table}"
  elif [[ "$(head -1 "${file}")" != "${header}" ]]; then
    note "run $(( n + 1 )) ${names[n]}: its table's columns differ; its rows are left out of ${table}"
    continue
  fi
  tail -n +2 "${file}" | awk -v OFS='\t' -v name="${names[n]}" '{ print name, $0 }' >> "${table}"
done
note "batch ended: ${failed} of ${#runs[@]} run(s) failed; table ${table}"
(( failed == 0 ))

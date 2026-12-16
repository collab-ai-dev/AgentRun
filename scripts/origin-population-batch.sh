#!/usr/bin/env bash
# Several cold-cell runs as one unattended batch, against one build.
#
#   scripts/origin-population-batch.sh --out DIR [--mount-base PATH] [--image-dir DIR]
#       [shared origin-populations.sh arguments...] --run 'LABEL: arguments' [--run ...]
#
# A cell can only vary what a node can vary while it runs; what the consumer's own configuration
# states (the plan it plays back, whether the playback installs, how wide a fault reads) a node
# reads once, at its start. A question about any of those takes more than one run, and the
# answer is worth something only if nothing else moved between them. So the shared arguments are
# given once, each run's own as a --run, and the runs go in order against one build: the first
# builds, every run after it is given --no-build.
#
# Each run gets its own scratch image, mount and report directory (DIR/<n>-<label>/). One table,
# DIR/populations.tsv, is written over all of them, its first column the run's label. Progress is
# appended to DIR/progress.log as each run ends, so a batch that outlives its terminal can still
# be read. Exit 0 when every run passed, 1 when any failed, 2 on a usage error.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2

usage() {
  sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

out=""
mount_base="/run/opb"
image_dir="/var/tmp"
shared=()
runs=()
while (( $# > 0 )); do
  case "$1" in
    --out) (( $# >= 2 )) || usage; out="$2"; shift 2 ;;
    --mount-base) (( $# >= 2 )) || usage; mount_base="$2"; shift 2 ;;
    --image-dir) (( $# >= 2 )) || usage; image_dir="$2"; shift 2 ;;
    --run) (( $# >= 2 )) || usage; runs+=("$2"); shift 2 ;;
    --image|--mount|--report-dir|--no-build)
      echo "origin-population-batch: $1 is the batch's to give each run" >&2
      usage ;;
    -h|--help) usage ;;
    *) shared+=("$1"); shift ;;
  esac
done
[[ -n "${out}" ]] || { echo "origin-population-batch: --out is required" >&2; usage; }
(( ${#runs[@]} > 0 )) || { echo "origin-population-batch: no --run given" >&2; usage; }
# The cold cell's mount takes at most 14 bytes (its deepest pager socket); the run's index is
# appended to the base.
(( ${#mount_base} + ${#runs[@]} / 10 + 1 <= 14 )) \
  || { echo "origin-population-batch: --mount-base ${mount_base} leaves no room under 14 bytes" >&2; exit 2; }
labels=()
for run in "${runs[@]}"; do
  [[ "${run}" =~ ^([A-Za-z0-9._-]+):(.*)$ ]] \
    || { echo "origin-population-batch: --run '${run}' is not 'LABEL: arguments'" >&2; exit 2; }
  label="${BASH_REMATCH[1]}"
  for seen in "${labels[@]}"; do
    [[ "${seen}" != "${label}" ]] || { echo "origin-population-batch: the label ${label} is given twice" >&2; exit 2; }
  done
  labels+=("${label}")
done
mkdir -p "${out}" || exit 2
progress="${out}/progress.log"
note() { printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" | tee -a "${progress}"; }

note "batch of ${#runs[@]} run(s); shared: ${shared[*]:-(none)}"
failed=0
for (( n = 0; n < ${#runs[@]}; n++ )); do
  run="${runs[n]}"
  label="${labels[n]}"
  [[ "${run}" =~ ^[^:]+:(.*)$ ]]
  read -r -a own <<< "${BASH_REMATCH[1]}"
  dir="${out}/$(( n + 1 ))-${label}"
  image="${image_dir}/origin-batch-$$-$(( n + 1 )).img"
  mount="${mount_base}$(( n + 1 ))"
  mkdir -p "${dir}"
  args=(--image "${image}" --mount "${mount}" --report-dir "${dir}")
  (( n > 0 )) && args+=(--no-build)
  note "run $(( n + 1 )) ${label}: starts (${own[*]:-no arguments of its own})"
  scripts/origin-populations.sh "${shared[@]}" "${own[@]}" "${args[@]}" > "${dir}/run.log" 2>&1
  status=$?
  rows=0
  [[ -f "${dir}/populations.tsv" ]] && rows=$(( $(wc -l < "${dir}/populations.tsv") - 1 ))
  (( rows < 0 )) && rows=0
  result="$(grep -E 'RESULT' "${dir}/run.log" | tail -1 | sed -E 's/^.*RESULT //')"
  note "run $(( n + 1 )) ${label}: exit ${status}, ${rows} cell(s); ${result:-no result line}; report ${dir}"
  if (( status != 0 )); then
    failed=$(( failed + 1 ))
    # A run that could not build leaves the batch without a build the others could share.
    if (( n == 0 )) && [[ ! -s "${dir}/populations.tsv" ]] && grep -q 'build failed' "${dir}/run.log"; then
      note "the first run's build failed; the batch stops"
      break
    fi
  fi
done

# One table over every run: the run's label, then each cell's row.
table="${out}/populations.tsv"
: > "${table}"
header=""
for (( n = 0; n < ${#runs[@]}; n++ )); do
  file="${out}/$(( n + 1 ))-${labels[n]}/populations.tsv"
  [[ -s "${file}" ]] || continue
  if [[ -z "${header}" ]]; then
    header="$(head -1 "${file}")"
    printf 'run\t%s\n' "${header}" > "${table}"
  elif [[ "$(head -1 "${file}")" != "${header}" ]]; then
    note "run $(( n + 1 )) ${labels[n]}: its table's columns differ; its rows are left out of ${table}"
    continue
  fi
  tail -n +2 "${file}" | sed "s/^/${labels[n]}\t/" >> "${table}"
done
note "batch ended: ${failed} of ${#runs[@]} run(s) failed; table ${table}"
(( failed == 0 ))

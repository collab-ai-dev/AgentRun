#!/usr/bin/env bash
# Bursts of creates of a registered template through the cell, alone and beside creates of a
# second template that its nodes must pull from the origin.
#
# Run by scripts/managed-cell-acceptance.sh --burst over a cell it stands up; it asserts the
# environment the cell passes rather than building one. The cell ends its first sandbox before,
# so the bursts count the cell's room from none.
#
#   CELL_BURST_CONCURRENCY (16)        creates in flight; the warm-up is as many, so a node's
#                                      first pull is outside the samples
#   CELL_BURST_SAMPLES (64)            creates measured
#   CELL_BURST_ORIGIN_CONCURRENCY (4)  creates of the origin template kept in flight beside
#   --placement K=V                    passed by the cell; recorded in the report
#
# Prints PASS, FAIL and LATENCY lines the cell relays; exit 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

: "${CELL_API_ENDPOINT:?}" "${CELL_TENANT_TOKEN_FILE:?}" "${CELL_TENANT_ID:?}" "${CELL_BENCH_BIN:?}"
: "${CELL_BENCH_VCPUS:?}" "${CELL_BENCH_MEM_MIB:?}" "${CELL_TEMPLATE:?}" "${CELL_REMOTE_IMAGE_BIN:?}"
: "${CELL_ORIGIN_CONFIG:?}" "${CELL_TEMPLATE_OBJECTS:?}" "${CELL_ORIGIN_TEMPLATE_OBJECTS:?}" "${CELL_ACCEPTANCE_DIR:?}" "${CELL_REPORT_DIR:?}"

placement=()
while (( $# > 0 )); do
  case "$1" in
    --placement=*) placement+=("${1#--placement=}"); shift ;;
    --placement) (( $# >= 2 )) || acc_die "--placement needs K=V"; placement+=("$2"); shift 2 ;;
    *) acc_die "unknown argument: $1" ;;
  esac
done

concurrency="${CELL_BURST_CONCURRENCY:-16}"
samples="${CELL_BURST_SAMPLES:-64}"
origin_concurrency="${CELL_BURST_ORIGIN_CONCURRENCY:-4}"
for value in "${concurrency}" "${samples}" "${origin_concurrency}"; do
  [[ "${value}" =~ ^[0-9]+$ ]] || acc_die "a burst setting is no count: ${value}"
done
(( concurrency + origin_concurrency <= 64 )) \
  || acc_die "a burst of ${concurrency} beside ${origin_concurrency} origin creates exceeds 64 in flight"
dir="${CELL_REPORT_DIR}/burst"
mkdir -p "${dir}"
(( ${#placement[@]} > 0 )) && acc_note "the nodes' placement settings: ${placement[*]}"

# The templates' manifests, from the encoder's reports beside the objects: a drill that cannot
# register its templates cannot run.
manifest="$(acc_overlay_digest "${CELL_TEMPLATE_OBJECTS}")"
[[ -n "${manifest}" ]] || acc_die "the overlay root ${CELL_TEMPLATE_OBJECTS} names no manifest"
origin_manifest="$(acc_overlay_digest "${CELL_ORIGIN_TEMPLATE_OBJECTS}")"
[[ -n "${origin_manifest}" ]] || acc_die "the overlay root ${CELL_ORIGIN_TEMPLATE_OBJECTS} names no manifest"
[[ "${origin_manifest}" != "${manifest}" ]] || acc_die "the two templates of the burst are one image: the second pulls nothing"

register() { # <name> <objects> <manifest>: publishes an image and registers it under the tenant
  local name="$1" objects="$2" manifest="$3" reg="${dir}/${1}-registration.json" status
  "${CELL_REMOTE_IMAGE_BIN}" publish --dir "${objects}" --origin "${CELL_ORIGIN_CONFIG}" \
    --manifest "${manifest}" \
    --backend "${ACC_TEMPLATE_BACKEND:-firecracker}" > "${reg}" 2>> "${dir}/remote-image.log" \
    || { acc_fail "the template ${name} was not published: $(tail -2 "${dir}/remote-image.log" | tr '\n' ' ')"; return 1; }
  status="$(curl -sS -o "${dir}/${name}-put.json" -w '%{http_code}' -X PUT --max-time 60 \
    -H "Authorization: Bearer $(cat "${CELL_TENANT_TOKEN_FILE}")" -H 'content-type: application/json' \
    --data-binary "@${reg}" "${CELL_API_ENDPOINT}/v1/templates/${CELL_TENANT_ID}/${name}" 2>> "${dir}/curl.log")"
  acc_expect "the template ${CELL_TENANT_ID}/${name} is registered" 201 "${status}" \
    || { acc_note "its answer: $(head -c 300 "${dir}/${name}-put.json")"; return 1; }
}

# The level the bench runs: the cell's own where this tree's bench has it, else the template
# level through the cell's public API, which creates from the same registered template.
level=managed-template
if ! "${CELL_BENCH_BIN}" --help 2>/dev/null | grep -q 'managed-template'; then
  level=template
  acc_skip "the managed-template level: this tree's bench has none; the template level runs through the cell"
fi

burst() { # <series> [extra bench arguments...]
  local series="$1"
  shift
  # The report of a run before is not this one's.
  rm -f "${dir}/${series}.json"
  if "${CELL_BENCH_BIN}" --endpoint "${CELL_API_ENDPOINT}" --token-file "${CELL_TENANT_TOKEN_FILE}" \
      --level "${level}" --template "${CELL_TENANT_ID}/burst" --vcpus "${CELL_BENCH_VCPUS}" \
      --mem-mib "${CELL_BENCH_MEM_MIB}" --concurrency "${concurrency}" --warmup "${concurrency}" \
      --samples "${samples}" "$@" --output "${dir}/${series}.json" > "${dir}/${series}.log" 2>&1; then
    acc_pass "the ${series} burst of ${samples} at ${concurrency} in flight ran"
  else
    acc_fail "the ${series} burst failed: $(tail -3 "${dir}/${series}.log" | tr '\n' ' ')"
  fi
  burst_counts "${dir}/${series}.json" "${series}" "${dir}/${series}.counts"
}

burst_counts() { # <report> <series> <file>: judges what the burst's creates came to
  if [[ ! -s "$1" ]] || ! python3 -I - "$1" "$2" > "$3" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
series = sys.argv[2]
population = report.get("populations", {}).get("create") or {}
measured = population.get("count", 0)
# A report without the counts is no report of zero.
if "creates" not in report:
    sys.exit(1)
level, beside = report["creates"], report.get("beside") or {"answered": 0, "refused": 0, "failed": 0}
refused = level["refused"] + beside["refused"]
failed = level["failed"] + beside["failed"]
print(level["answered"], refused, failed)
print(f"LATENCY burst {series}: wall_us p50 {population.get('p50_us', '-')} p99 {population.get('p99_us', '-')}; "
      f"measured_samples {measured}; refused_creates {refused}; failed_creates {failed}")
PY
  then
    acc_fail "the $2 burst left no report that counts its creates"
    return 1
  fi
  sed -n '2p' "$3"
  local answered refused failed
  read -r answered refused failed < "$3"
  acc_expect "no create of the $2 burst was refused" 0 "${refused}"
  acc_expect "no create of the $2 burst failed" 0 "${failed}"
  if (( answered >= samples )); then
    acc_pass "the $2 burst's creates were served (${answered})"
  else
    acc_fail "only ${answered} creates of the $2 burst were served, of ${samples}"
  fi
}

register burst "${CELL_TEMPLATE_OBJECTS}" "${manifest}" || exit 1
burst alone
if (( origin_concurrency > 0 )); then
  register burst-origin "${CELL_ORIGIN_TEMPLATE_OBJECTS}" "${origin_manifest}" || exit 1
  burst results --origin-template "${CELL_TENANT_ID}/burst-origin" --origin-concurrency "${origin_concurrency}"
fi
acc_verdict

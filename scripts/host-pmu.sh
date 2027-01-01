#!/usr/bin/env bash
# How busy a host's cores are, and how often a thread has its core alone: 5 s of every minute.
#
# A host's CPUs come in pairs that share a core, so a command slows down long before every CPU is
# busy. `alone_pct` is the share of the busy time in which the other thread of the core was idle.
#
# usage: scripts/host-pmu.sh --out FILE [--every SECS] [--for SECS] [--stop-file FILE] [--duration SECS]
#
#   --out FILE        the readings, tab-separated, one a line under a header
#   --every SECS      [60] from one reading's start to the next one's
#   --for SECS        [5] the length of a reading
#   --stop-file FILE  end once this file exists
#   --duration SECS   end after this long
#
# The events are those of Sapphire Rapids and Emerald Rapids. On another CPU the script names the
# missing ones and stops: the same meanings have other names there (`perf list`). It reads the
# counters of the whole host, so it needs root, or kernel.perf_event_paranoid at 0 or less; it
# changes neither.
set -euo pipefail
export LC_ALL=C

EVENTS=(cycles instructions cpu_clk_unhalted.one_thread_active cpu_clk_unhalted.ref_distributed
  cpu_clk_unhalted.ref_tsc LLC-loads LLC-load-misses memory_activity.stalls_l3_miss)

usage() {
  sed -n '7,13p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

die() {
  printf 'host-pmu: %s\n' "$*" >&2
  exit 1
}

# pmu_row: perf's fields on stdin, separated by commas, to one line of the table; an event that
# perf did not count is a dash, and so is what is made of it.
pmu_row() {
  awk -F, -v at="$1" '
    function part(a, b, by) { return (a in n && b in n && n[b] > 0) ? sprintf("%.*f", by == 100 ? 1 : 3, by * n[a] / n[b]) : "-" }
    $1 ~ /^[0-9]+$/ { name = $3; sub(/:.*/, "", name); n[name] = $1 }
    END {
      row = at
      split("cycles instructions cpu_clk_unhalted.ref_tsc LLC-loads LLC-load-misses", raw, " ")
      for (i = 1; i in raw; i++) row = row "\t" (raw[i] in n ? n[raw[i]] : "-")
      row = row "\t" part("instructions", "cycles", 1)
      row = row "\t" part("cpu_clk_unhalted.one_thread_active", "cpu_clk_unhalted.ref_distributed", 100)
      row = row "\t" part("LLC-load-misses", "LLC-loads", 100)
      row = row "\t" part("memory_activity.stalls_l3_miss", "cycles", 100)
      print row
    }'
}
PMU_HEADER='unix_ms\tcycles\tinstructions\tref_tsc\tllc_loads\tllc_load_misses\tinstructions_a_cycle\talone_pct\tllc_miss_pct\tl3_stall_pct'

# Sourced, the file defines the two and runs nothing.
[[ "${BASH_SOURCE[0]}" == "$0" ]] || return 0

out= every=60 for_secs=5 stop_file= duration=
while (($#)); do
  case "$1" in
    --out) out="${2:-}"; shift 2 || usage ;;
    --every) every="${2:-}"; shift 2 || usage ;;
    --for) for_secs="${2:-}"; shift 2 || usage ;;
    --stop-file) stop_file="${2:-}"; shift 2 || usage ;;
    --duration) duration="${2:-}"; shift 2 || usage ;;
    *) usage ;;
  esac
done
[[ -n "${out}" ]] || usage
for number in "${every}" "${for_secs}" "${duration:-1}"; do
  [[ "${number}" =~ ^[0-9]+$ && "${number}" -gt 0 ]] || usage
done
(( for_secs <= every )) || die "a reading of ${for_secs} s does not fit into ${every} s"
[[ "$(uname -s)" == Linux ]] || die "Linux only: it reads the CPUs' counters through perf"
command -v perf > /dev/null || die "needs perf"

list=$(IFS=,; echo "${EVENTS[*]}")
missing=()
for event in "${EVENTS[@]}"; do
  perf stat -a -x, -e "${event}" -- true > /dev/null 2>&1 || missing+=("${event}")
done
((${#missing[@]} == 0)) || die "this host's perf counts no ${missing[*]}: no figure of another event stands for it"

printf "${PMU_HEADER}\n" > "${out}"
began=${SECONDS}
while [[ -z "${stop_file}" || ! -e "${stop_file}" ]]; do
  started=${SECONDS}
  at=$(date +%s%3N)
  perf stat -a -x, -e "${list}" -- sleep "${for_secs}" 2>&1 > /dev/null | pmu_row "${at}" >> "${out}"
  [[ -z "${duration}" ]] || (( SECONDS - began < duration )) || break
  while (( SECONDS - started < every )); do
    [[ -z "${stop_file}" || ! -e "${stop_file}" ]] || break 2
    sleep 1
  done
done

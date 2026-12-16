#!/usr/bin/env bash
# Shared by scripts/ci.sh and scripts/check-ci.sh: the result directory a CI run writes, and the
# helpers that write and read it. Sourced, never run; every name it defines starts with ci_ or CI_.
#
# A run's directory holds:
#   ci.tsv        one row per gate: name, status (ok, FAIL or SKIP), seconds, log file
#   <gate>.log    each gate's whole output
#   ci.json       the run: the tree's commit, whether it was dirty and the digest of its state,
#                 the host, the scheduling priority it started at, start and end, every gate
#   summary.txt   a timestamped line per gate, then the RESULT line
#
# A gate's status is its command's exit status alone; a gate that cannot run here is a SKIP that
# says why, and a SKIP is listed in the RESULT line so a green run never hides one.
set -euo pipefail
export LC_ALL=C

CI_ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# The gates of scripts/verify.py that a run may leave out by name; every other gate must run.
CI_SKIPPABLE="cargo-deny e2b-conformance doc-commands store-postgres"

CI_OUT=
CI_SUMMARY=/dev/null
CI_TSV=/dev/null
CI_FAILED=0
CI_SKIPPED=0
CI_PASSED=0
CI_STARTED_MS=0

# The wall clock in milliseconds, from bash's own clock (a coreutils `date` may ignore %3N).
ci_now_ms() {
    if [ -n "${EPOCHREALTIME:-}" ]; then
        local t=${EPOCHREALTIME/[.,]/}
        echo $((10#$t / 1000))
    else
        local s
        printf -v s '%(%s)T' -1
        echo $((s * 1000))
    fi
}

ci_clock() { printf '%(%H:%M:%S)T' -1; }

# ci_line <text>: a timestamped line to standard output and the summary.
ci_line() { printf '%s %s\n' "$(ci_clock)" "$*" | tee -a "${CI_SUMMARY}"; }

ci_die() {
    echo "$(basename "$0"): $*" >&2
    exit 2
}

# ci_out_init <dir>: a fresh result directory; the summary and the table start empty.
ci_out_init() {
    CI_OUT=$1
    mkdir -p "${CI_OUT}" || ci_die "cannot make ${CI_OUT}"
    CI_OUT=$(cd "${CI_OUT}" && pwd)
    CI_SUMMARY="${CI_OUT}/summary.txt"
    CI_TSV="${CI_OUT}/ci.tsv"
    : > "${CI_SUMMARY}"
    : > "${CI_TSV}"
    CI_FAILED=0
    CI_SKIPPED=0
    CI_PASSED=0
    CI_STARTED_MS=$(ci_now_ms)
}

# ci_log_name <gate>: the gate's log file name (a gate name may hold a colon).
ci_log_name() { printf '%s.log' "${1//[^A-Za-z0-9._-]/_}"; }

# ci_step <gate> <command...>: runs one gate, its output to its log, and records it. Never fails
# the caller: the verdict is in the table and in CI_FAILED.
ci_step() {
    local name=$1
    shift
    local log
    log="${CI_OUT}/$(ci_log_name "${name}")"
    local start end status=0
    start=$(ci_now_ms)
    echo "==> ${name}: $*" > "${log}"
    "$@" >> "${log}" 2>&1 || status=$?
    end=$(ci_now_ms)
    local secs=$(((end - start + 500) / 1000))
    if [ "${status}" -eq 0 ]; then
        CI_PASSED=$((CI_PASSED + 1))
        printf '%s\tok\t%s\t%s\n' "${name}" "${secs}" "$(basename "${log}")" >> "${CI_TSV}"
        ci_line "ok   ${name} (${secs} s)"
    else
        CI_FAILED=$((CI_FAILED + 1))
        printf '%s\tFAIL\t%s\t%s\n' "${name}" "${secs}" "$(basename "${log}")" >> "${CI_TSV}"
        ci_line "FAIL ${name} (${secs} s, exit ${status}): $(ci_last_line "${log}")"
    fi
    return 0
}

# ci_skip <gate> <why>
ci_skip() {
    CI_SKIPPED=$((CI_SKIPPED + 1))
    printf '%s\tSKIP\t0\t-\n' "$1" >> "${CI_TSV}"
    ci_line "SKIP $1: $2"
}

# ci_last_line <log>: the last line of a log that is not blank, for a FAIL line.
ci_last_line() { grep -v '^[[:space:]]*$' "$1" 2>/dev/null | tail -1 | cut -c1-200; }

ci_commit() { git -C "$1" rev-parse HEAD 2>/dev/null || echo unknown; }

# ci_dirty <tree>: how many paths differ from the commit (tracked changes and untracked files).
ci_dirty() { git -C "$1" status --porcelain --untracked-files=normal 2>/dev/null | wc -l | tr -d ' '; }

# ci_tree_digest <tree>: the digest of the tree's state: its commit, its diff against the commit,
# and the bytes of each untracked file, so a dirty tree is named by what it holds.
ci_tree_digest() {
    local tree=$1
    {
        git -C "${tree}" rev-parse HEAD 2>/dev/null || echo unknown
        git -C "${tree}" diff HEAD --binary 2>/dev/null || true
        git -C "${tree}" ls-files --others --exclude-standard -z 2>/dev/null |
            (cd "${tree}" && xargs -0 -r sha256sum 2>/dev/null) | sort || true
    } | sha256sum | cut -c1-64
}

# ci_priority: "<policy> <nice>" of this shell: policy TS (the default, SCHED_OTHER) or another.
ci_priority() {
    local nice policy
    nice=$(ps -o ni= -p $$ 2>/dev/null | tr -d ' ')
    policy=$(ps -o cls= -p $$ 2>/dev/null | tr -d ' ' || true)
    echo "${policy:-TS} ${nice:-0}"
}

# ci_priority_problem: empty when this shell runs at the scheduler's own priority (SCHED_OTHER,
# nice 0), else what differs. A test of the workspace asserts the priority its threads take
# relative to the one it starts at, which must be the default.
ci_priority_problem() {
    local policy nice
    read -r policy nice < <(ci_priority)
    if [ "${policy}" != TS ] && [ "${policy}" != "-" ]; then
        echo "the run's scheduling policy is ${policy}, not the default"
    elif [ "${nice}" != 0 ]; then
        echo "the run's nice value is ${nice}, not 0"
    fi
}

# ci_verify_gates <tree>: every gate of the tree's scripts/verify.py, in its order.
ci_verify_gates() {
    python3 "$1/scripts/verify.py" --list | sed 's/ (skippable)$//'
}

ci_is_skippable() {
    local gate
    for gate in ${CI_SKIPPABLE}; do
        [ "${gate}" = "$1" ] && return 0
    done
    return 1
}

# ci_json_write <tree>: ci.json from the table and the run's facts.
ci_json_write() {
    local tree=$1
    local policy nice
    read -r policy nice < <(ci_priority)
    CI_JSON_COMMIT=$(ci_commit "${tree}") \
    CI_JSON_DIRTY=$(ci_dirty "${tree}") \
    CI_JSON_DIGEST=$(ci_tree_digest "${tree}") \
    CI_JSON_HOST=$(hostname 2>/dev/null || echo unknown) \
    CI_JSON_OS=$(uname -s) \
    CI_JSON_ARCH=$(uname -m) \
    CI_JSON_KERNEL=$(uname -r) \
    CI_JSON_POLICY="${policy}" \
    CI_JSON_NICE="${nice}" \
    CI_JSON_STARTED="${CI_STARTED_MS}" \
    CI_JSON_ENDED=$(ci_now_ms) \
    CI_JSON_TSV="${CI_TSV}" \
        python3 -I - "${CI_OUT}/ci.json" <<'PY'
import json, os, sys
env = os.environ
gates = []
with open(env["CI_JSON_TSV"], encoding="utf-8") as table:
    for row in table:
        name, status, secs, log = row.rstrip("\n").split("\t")
        gates.append({"name": name, "status": status, "seconds": int(secs), "log": log})
failed = [g["name"] for g in gates if g["status"] == "FAIL"]
document = {
    "commit": env["CI_JSON_COMMIT"],
    "dirty_paths": int(env["CI_JSON_DIRTY"]),
    "tree_sha256": env["CI_JSON_DIGEST"],
    "host": env["CI_JSON_HOST"],
    "os": env["CI_JSON_OS"],
    "arch": env["CI_JSON_ARCH"],
    "kernel": env["CI_JSON_KERNEL"],
    "priority": {"policy": env["CI_JSON_POLICY"], "nice": int(env["CI_JSON_NICE"] or 0)},
    "started_ms": int(env["CI_JSON_STARTED"]),
    "ended_ms": int(env["CI_JSON_ENDED"]),
    "gates": gates,
    "failed": failed,
    "result": "failed" if failed else "passed",
}
with open(sys.argv[1] + ".tmp", "w", encoding="utf-8") as out:
    json.dump(document, out, indent=2, sort_keys=True)
    out.write("\n")
os.replace(sys.argv[1] + ".tmp", sys.argv[1])
PY
}

# ci_result: the RESULT line, and the status the run exits with.
ci_result() {
    local what=$1
    if [ "${CI_FAILED}" -gt 0 ]; then
        ci_line "RESULT ${CI_FAILED} ${what}(s) failed, ${CI_PASSED} passed, ${CI_SKIPPED} skipped; report in ${CI_OUT}"
        return 1
    fi
    ci_line "RESULT ci passed: ${CI_PASSED} ${what}(s), ${CI_SKIPPED} skipped; report in ${CI_OUT}"
    return 0
}

# ci_json_get <file> <key...>: one value of a JSON document by a path of keys and indexes.
ci_json_get() {
    python3 -I - "$@" <<'PY'
import json, sys
value = json.load(open(sys.argv[1], encoding="utf-8"))
for key in sys.argv[2:]:
    value = value[int(key)] if isinstance(value, list) else value[key]
print(json.dumps(value) if isinstance(value, (dict, list, bool)) or value is None else value)
PY
}

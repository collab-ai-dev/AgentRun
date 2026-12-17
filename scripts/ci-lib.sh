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
# A gate's status is its command's exit status alone. A run fails closed: a gate that cannot run
# here (a tool or target the host lacks), a gate a run leaves out by default, and a gate this tree
# cannot run yet are each a FAIL that says why; only a gate --skip names is a SKIP, and a SKIP is
# listed in the RESULT line so a green run never hides one.
set -euo pipefail
export LC_ALL=C

CI_ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)

CI_OUT=
CI_SUMMARY=/dev/null
CI_TSV=/dev/null
CI_FAILED=0
CI_SKIPPED=0
CI_PASSED=0
CI_STARTED_MS=0
CI_UNPORTED=()

# The gates of other targets: each a clippy run of the crates the workspace builds for a target the
# node never runs on, as "<target>|<package> <package>...". A gate is listed where the tree has
# every one of its crates.
CI_TARGET_GATES=(
    "x86_64-pc-windows-gnu|agentrun-windows-agent agentrun-windows-desktop"
    "wasm32-unknown-unknown|agentrun-desktop-web"
)

# The gates this tree cannot run yet, as "<gate>|<what is missing>". Each fails by name, so a run
# never passes without them; a gate leaves this list when what it checks is built.
CI_UNPORTED_GATES=(
    "generated-typescript|this tree generates no TypeScript client of its control-plane, sandbox or agent-wire contracts, so no compiler checks one"
    "generated-python|this tree generates no Python client of its control-plane, sandbox or agent-wire contracts, so none is compiled"
    "no-re-exports|scripts/verify.py's code-rules gate has no rule against a crate re-exporting another's items"
    "sentry-view-matrix|this tree holds no census of the sentry's calls and mount rules, and no check of its matrix"
    "windows-image|this tree has no Windows image preparation, and so no offline evidence of it to check"
    "macos-image|this tree has no macOS image recipe (OpenCore fit, Setup Assistant choice, login file)"
    "docs-tree|no check of this tree reads the documentation tree's links, layout, headers, record IDs or generated indexes"
    "doc-script-commands|scripts/verify.py's doc-commands gate checks the commands of the binaries a page documents, not the flags and arguments of the scripts it documents"
)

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
    CI_UNPORTED=()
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

# ci_skip <gate> <why>: a gate --skip names; the only way a gate is left out without failing.
ci_skip() {
    CI_SKIPPED=$((CI_SKIPPED + 1))
    printf '%s\tSKIP\t0\t-\n' "$1" >> "${CI_TSV}"
    ci_line "SKIP $1: $2"
}

# _ci_failed_without_run <gate> <text>: a FAIL row for a gate whose command never ran, with the
# text as its log.
_ci_failed_without_run() {
    local log
    log="${CI_OUT}/$(ci_log_name "$1")"
    printf '%s\n' "$2" > "${log}"
    CI_FAILED=$((CI_FAILED + 1))
    printf '%s\tFAIL\t0\t%s\n' "$1" "$(basename "${log}")" >> "${CI_TSV}"
    ci_line "FAIL $1: $2"
}

# ci_not_run <gate> <why>: a gate that did not run, though --skip does not name it: a failure,
# since nothing left out counts as passed.
ci_not_run() {
    _ci_failed_without_run "$1" "not run: $2 (--skip $1 leaves it out)"
}

# ci_unported <gate> <why>: a gate this tree cannot run yet: a failure naming what is missing.
ci_unported() {
    CI_UNPORTED+=("$1")
    _ci_failed_without_run "$1" "not yet ported: $1: $2"
}

# ci_unported_why <gate>: what a gate of CI_UNPORTED_GATES lacks; status 1 for any other gate.
ci_unported_why() {
    local entry
    for entry in "${CI_UNPORTED_GATES[@]}"; do
        if [ "${entry%%|*}" = "$1" ]; then
            printf '%s\n' "${entry#*|}"
            return 0
        fi
    done
    return 1
}

# ci_target_packages <target>: the packages of a target gate, one per line; status 1 for no such
# gate.
ci_target_packages() {
    local entry
    for entry in "${CI_TARGET_GATES[@]}"; do
        if [ "${entry%%|*}" = "$1" ]; then
            printf '%s\n' ${entry#*|}
            return 0
        fi
    done
    return 1
}

# ci_has_package <tree> <package>: whether the tree's workspace has a crate of that name.
ci_has_package() {
    grep -qs "^name = \"$2\"" "$1"/crates/*/*/Cargo.toml
}

# ci_gates <tree>: every gate of the tree, in the order a run takes them: verify's own as
# verify:<gate>, the derived state's Redis suite, the other targets' clippy as clippy:<target>,
# then the gates the tree cannot run yet.
ci_gates() {
    local tree=$1 gate entry package complete
    while IFS= read -r gate; do
        printf 'verify:%s\n' "${gate}"
    done < <(ci_verify_gates "${tree}")
    echo derived-redis
    for entry in "${CI_TARGET_GATES[@]}"; do
        complete=1
        for package in ${entry#*|}; do
            ci_has_package "${tree}" "${package}" || complete=0
        done
        [ "${complete}" -eq 1 ] && printf 'clippy:%s\n' "${entry%%|*}"
    done
    for entry in "${CI_UNPORTED_GATES[@]}"; do
        printf '%s\n' "${entry%%|*}"
    done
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
        local unported=""
        [ "${#CI_UNPORTED[@]}" -eq 0 ] || unported=" (not yet ported: ${CI_UNPORTED[*]})"
        ci_line "RESULT ${CI_FAILED} ${what}(s) failed${unported}, ${CI_PASSED} passed, ${CI_SKIPPED} skipped; report in ${CI_OUT}"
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

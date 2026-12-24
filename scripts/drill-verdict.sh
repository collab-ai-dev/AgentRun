#!/usr/bin/env bash
# The verdict of a drill: what its steps came to, the list of the steps AgentRun cannot take yet,
# and the RESULT line. acceptance-lib.sh sources this file; a bash 3.2 runs it too, so
# drill-verdict.test.py proves it on every development machine.
#
# A step comes to one of four things:
#
#   PASS      it ran, and the product did what the step says.
#   FAIL      it ran, and the product did not. Only these decide the exit status.
#   UNPORTED  it did not run: AgentRun lacks what it needs, scripts/unported-steps.tsv names the
#             step, and an open issue says what is missing. A strict run (ACC_STRICT=1), the one
#             before a release, does not pass with one.
#   SKIP      it did not run: this host or the run's options leave it out.
#
# The list can only shrink: a step missing from it fails when it cannot be taken, and a listed step
# that passes fails until its line is removed.

ACC_VERDICT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${ACC_FAILURES:=0}"
: "${ACC_STRICT:=0}"
: "${ACC_UNPORTED_STEPS:=${ACC_VERDICT_DIR}/unported-steps.tsv}"
ACC_PASSES=0
ACC_SKIPS=0
ACC_UNPORTED=()

# The rows of the list that are this drill's: a pattern and an issue each. The drill is the script
# that runs; a sub-drill is a process of its own.
ACC_DRILL="$(basename "$0" .sh)"
ACC_LISTED_STEP=()
ACC_LISTED_ISSUE=()

# _acc_step_pattern <step>: the listed step as a bash pattern: `*` stands for what a drill fills in
# (a label, a size), and every other character for itself.
_acc_step_pattern() {
  local text="$1"
  text="${text//\\/\\\\}"
  text="${text//\?/\\?}"
  text="${text//\[/\\[}"
  text="${text//\(/\\(}"
  text="${text//\)/\\)}"
  text="${text//|/\\|}"
  printf '%s' "${text}"
}

_acc_read_listed() {
  local drill step issue
  [[ -r "${ACC_UNPORTED_STEPS}" ]] || return 0
  while IFS=$'\t' read -r drill step issue; do
    [[ "${drill}" == "${ACC_DRILL}" || "${drill}" == any ]] || continue
    ACC_LISTED_STEP+=("$(_acc_step_pattern "${step}")")
    ACC_LISTED_ISSUE+=("${issue}")
  done < "${ACC_UNPORTED_STEPS}"
}
_acc_read_listed

# _acc_listed <step>: the step's issue into ACC_ISSUE; status 1 for a step the list does not name.
_acc_listed() {
  local i
  for (( i = 0; i < ${#ACC_LISTED_STEP[@]}; i++ )); do
    # The pattern is meant as one.
    # shellcheck disable=SC2053
    if [[ "$1" == ${ACC_LISTED_STEP[i]} ]]; then
      ACC_ISSUE="${ACC_LISTED_ISSUE[i]}"
      return 0
    fi
  done
  return 1
}

# acc_pass <text> [<step>]: a passed step; <step> is its name where <text> says more than it. A
# listed step that passes is a failure: its line must go, or the next regression hides behind it.
acc_pass() {
  if _acc_listed "${2:-$1}"; then
    acc_fail "${2:-$1}: passed, but scripts/unported-steps.tsv lists it (issue ${ACC_ISSUE}): remove its line"
    return 0
  fi
  ACC_PASSES=$(( ACC_PASSES + 1 ))
  acc_note "PASS $1"
}

# acc_fail <text>: a failed step; the run goes on and its verdict is FAIL.
acc_fail() {
  ACC_FAILURES=$(( ${ACC_FAILURES:-0} + 1 ))
  acc_note "FAIL $*"
}

# acc_skip <text>: a step this host or this run's options leave out, and why.
acc_skip() {
  ACC_SKIPS=$(( ACC_SKIPS + 1 ))
  acc_note "SKIP $*"
}

# acc_ported <step>: status 0 when AgentRun can take the step, so the drill runs its body; 1 while
# the list names it, and the drill then says so with acc_unported. The body stays in the script,
# where the shell reads it, and runs as soon as the line is gone.
acc_ported() {
  ! _acc_listed "$1"
}

# acc_unported <step> <why>: a step the drill keeps and AgentRun cannot take yet. It neither passed
# nor failed: it did not run. One the list does not name is a failure.
acc_unported() {
  local step="${1:-}" why="${2:-}"
  if ! _acc_listed "${step}"; then
    acc_fail "${step}: cannot run and scripts/unported-steps.tsv does not list it: ${why}"
    return 0
  fi
  ACC_UNPORTED+=("${step}")
  acc_note "UNPORTED ${step}: ${why} (issue ${ACC_ISSUE})"
}

# acc_relay <name> <line>: a sub-drill's verdict line as this drill's own. Its own list was read
# there, so nothing is looked up again. Status 1 for a line that is no verdict.
acc_relay() {
  local name="$1" line="$2"
  case "${line}" in
    "PASS "*) ACC_PASSES=$(( ACC_PASSES + 1 )); acc_note "PASS ${name}: ${line#PASS }" ;;
    "FAIL "*) acc_fail "${name}: ${line#FAIL }" ;;
    "SKIP "*) acc_skip "${name}: ${line#SKIP }" ;;
    "UNPORTED "*)
      ACC_UNPORTED+=("${name}: ${line#UNPORTED }")
      acc_note "UNPORTED ${name}: ${line#UNPORTED }"
      ;;
    *) return 1 ;;
  esac
}

# acc_verdict: the run's status: 0 when no step failed and, in a strict run, none is unported.
acc_verdict() {
  (( ${ACC_FAILURES:-0} == 0 )) || return 1
  (( ACC_STRICT == 0 || ${#ACC_UNPORTED[@]} == 0 ))
}

# acc_result <what> [<report-dir>]: the RESULT line, the last of a drill, with every count; returns
# the run's status.
acc_result() {
  local status=0 word=passed
  acc_verdict || { status=1; word=failed; }
  acc_note "RESULT ${word}: ${ACC_PASSES} passed, ${ACC_FAILURES:-0} failed, ${#ACC_UNPORTED[@]} unported, ${ACC_SKIPS} skipped; $1${2:+; report in $2}"
  return "${status}"
}

# acc_read_result <log>: a drill's last RESULT line into ACC_RESULT, and its counts into
# ACC_RESULT_FAILED, ACC_RESULT_UNPORTED and ACC_RESULT_SKIPPED: empty where the line has none (a
# drill of an older tree, a CI run). Status 1 when the log has no RESULT line.
acc_read_result() {
  local counts='([0-9]+) failed, ([0-9]+) unported, ([0-9]+) skipped'
  ACC_RESULT="$(grep -E '^([0-9:]+ +)?RESULT ' "$1" 2>/dev/null | tail -1 | sed -E 's/^([0-9:]+ +)?RESULT +//')"
  ACC_RESULT_FAILED="" ACC_RESULT_UNPORTED="" ACC_RESULT_SKIPPED=""
  [[ -n "${ACC_RESULT}" ]] || return 1
  if [[ "${ACC_RESULT}" =~ ${counts} ]]; then
    ACC_RESULT_FAILED="${BASH_REMATCH[1]}"
    ACC_RESULT_UNPORTED="${BASH_REMATCH[2]}"
    ACC_RESULT_SKIPPED="${BASH_REMATCH[3]}"
  fi
}

# acc_item_status <exit-status>: what a whole drill came to, after acc_read_result: FAIL when it
# exited non-zero or a step of it failed, else PARTIAL when a step of it did not run because
# AgentRun lacks something, else PASS.
acc_item_status() {
  if (( $1 != 0 || ${ACC_RESULT_FAILED:-0} > 0 )); then
    echo FAIL
  elif (( ${ACC_RESULT_UNPORTED:-0} > 0 )); then
    echo PARTIAL
  else
    echo PASS
  fi
}

# acc_failed_steps <log>: the names of the steps that failed, one a line and sorted, without what
# each of them read, which differs from run to run.
acc_failed_steps() {
  grep -E '^([0-9:]+ +)?FAIL ' "$1" 2>/dev/null \
    | sed -E 's/^([0-9:]+ +)?FAIL +//; s/: expected .*$//' | LC_ALL=C sort -u
}

# acc_new_failures <log> <base-log>: the steps that fail in a run and did not in its base. This is
# the regression; the counts are not.
acc_new_failures() {
  LC_ALL=C comm -23 <(acc_failed_steps "$1") <(acc_failed_steps "$2")
}

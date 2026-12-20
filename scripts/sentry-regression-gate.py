#!/usr/bin/env python3
"""The gate of the sentry's final regression: one verdict a part, then the regression's.

Usage:
    sentry-regression-gate.py --inputs INPUTS_TXT
        --gvisor RUN_DIR --gvisor-baseline NATIVE_TSV [--gvisor-reference SENTRY_TSV]
        --census RUN_DIR --census-fuzz RUN_DIR --census-one-user RUN_DIR [--census-soak RUN_DIR]
        --runtime NAME=RUN_DIR,NATIVE_TSV[,REFERENCE_TSV]   (repeatable; one for each runtime)
        --lock-order RUN_DIR_OR_LOG (repeatable) --agent-drills RUN_DIR
        [--ran-again "PART..." --gate-before FILE]

Each part's run directory is laid out as its run.sh leaves it: run.log (the guest's console),
exit-status, digests (`<name> <SHA-256>` of the kernel and the builds the guest ran), init/ (with
the run's filter) and res/ (the results disk). Every part is held, in this order, to: no fault of
the guest's kernel on its console; a run.sh that ended with 0; digests equal to those of its roles
in the inputs; its results; and, for a census, the sentry's MD5. Then its suite's comparison runs
(the copies beside this script: sentry-syscall-tests/compare.py, sentry-runtime-tests/gate.py,
sentry-census/compare.py, sentry-lock-order.py) and every REGRESSION line counts. A reference (a
sentry run of the base branch) excuses only what it fails or skips itself; without one each
regression fails its part.

Prints `pass|FAIL <part> <detail>` for each part, notes indented by 6, a `note` line where parts
ran again, and last `SENTRY REGRESSION PASSES` or `SENTRY REGRESSION FAILS`. Exit 0 when every part
passes, 1 when one fails or is missing (a --runtime that is not NAME=RUN_DIR,NATIVE_TSV[,REFERENCE_TSV]
fails its part), 2 on a usage error (a required input not named).

Standard library only.
"""

import argparse
import csv
import glob
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RUNTIMES = ("python3.12.3", "go1.22", "nodejs22.2.0", "php8.5.11", "java21")
ROLES = ("kernel", "sentry", "gvisor-sentry", "lock-order-sentry", "fuzzer")
NATIVE_ONLY = 0.04
NATIVE_ONLY_MIN = 20
FUZZ_SECONDS = 600
FUZZ_FIRST = {"all": r"fuzz: seed \d+", "fuzz": r"fuzz: the default seed"}

REGRESSION = re.compile(r"^REGRESSION: ([^\t]+)\t(.+) \(([^()]*)\)$")
KERNEL_FAULT = re.compile(r"(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )"
                          r"(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)")
QEMU_SIGNAL = re.compile(r"^qemu-system-[^:\s]+: terminating on signal (\d+)(?: from pid (\d+))?", re.M)
EXIT_STATUS = {2: "a usage error", 3: "the guest never booted", 4: "the guest did not finish",
               5: "the suite's runner failed", 6: "the guest's kernel reported a fault"}
SHA256 = re.compile(r"^[0-9a-f]{64}$")
MD5 = re.compile(r"^[0-9a-f]{32}$")
SUMMARY = re.compile(r"^workloads (\d+), regressions (\d+)", re.M)
CENSUS_BAD = re.compile(r"(?:^|\s)REGRESSION(?:\s|$)")   # the word, with a space or a line's end on each side


class Gate:
    def __init__(self, out):
        self.out = out
        self.failed = 0

    def say(self, line):
        print(line, file=self.out)

    def report(self, part, ok, detail, new=(), old=(), notes=()):
        """One verdict line; then notes, the regressions it counts and those the reference excuses."""
        if not ok:
            self.failed += 1
        self.say(f"{'pass' if ok else 'FAIL':<5} {part:<22} {detail}".rstrip())
        for note in notes:
            self.say(f"      {note}")
        for g, c, reason in new:
            self.say(f"      regression: {g}\t{c}" + (f" ({reason})" if reason is not None else ""))
        for g, c, reason in old:
            self.say(f"      fails in the reference too: {g}\t{c} ({reason})")
        return ok


# ---------------------------------------------------------------- files


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def rows(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return [line.split() for line in f if line.strip()]


def meta(run_dir):
    """{key: [words]} of res/meta; the first line of a key holds."""
    out = {}
    for line in read(os.path.join(run_dir, "res", "meta")).splitlines():
        words = line.split()
        if words:
            out.setdefault(words[0], words[1:])
    return out


def read_inputs(path):
    """{role: (sha256, md5)} of the lines whose digests are whole; the kernel has no MD5."""
    out = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            words = line.split()
            if len(words) >= 2 and words[0] == "kernel" and SHA256.match(words[-1]):
                out["kernel"] = (words[-1], None)
            elif len(words) >= 5 and words[0] == "binary" and SHA256.match(words[-2]) and MD5.match(words[-1]):
                out[words[1]] = (words[-2], words[-1])
    return out


def header(script):
    """The first line of a census workload, when it is its header."""
    first = read(script).split("\n", 1)[0]
    return first if first.startswith("# census:") else ""


def workloads():
    """{name: header} of every workload of the gate's copy of the census."""
    out = {}
    for script in sorted(glob.glob(os.path.join(HERE, "sentry-census", "w", "*.sh"))):
        out[os.path.basename(script)[: -len(".sh")]] = header(script)
    return out


def modes(head):
    m = re.search(r"\bmodes=(\S+)", head)
    return (m.group(1) if m else "native,sentry").split(",")


def compare(*argv):
    """Run one suite's comparison with this interpreter: (exit code, output lines)."""
    done = subprocess.run([sys.executable, *argv], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                          env=dict(os.environ, PYTHONDONTWRITEBYTECODE="1"))
    return done.returncode, done.stdout.splitlines()


# ---------------------------------------------------------------- the checks of every part


def faults(run_dir):
    found = []
    for line in read(os.path.join(run_dir, "run.log")).splitlines():
        if KERNEL_FAULT.search(line):
            found.append(line)
            if len(found) == 5:
                break
    return found


def ended(run_dir):
    try:
        with open(os.path.join(run_dir, "exit-status")) as f:
            status = f.read().strip()
    except OSError:
        why = "no exit-status: its run.sh did not end, or one that records none made it"
    else:
        if status == "0":
            return None
        why = f"its run.sh exited with {status}"
        if status.isdigit():
            n = int(status)
            if n in EXIT_STATUS:
                why += f": {EXIT_STATUS[n]}"
            elif n > 128:
                why += f": signal {n - 128}"
    m = QEMU_SIGNAL.search(read(os.path.join(run_dir, "run.log")))
    if m:
        sender = f" from process {m.group(2)}" if m.group(2) else ""
        why += f"; signal {m.group(1)}{sender} ended its QEMU: the guest was stopped from outside"
    return why


def builds(run_dir, inputs, sentry_role, need=("kernel", "sentry"), oci_role="oci"):
    try:
        with open(os.path.join(run_dir, "digests")) as f:
            got = dict(line.split()[:2] for line in f if len(line.split()) >= 2)
    except OSError:
        return "no digests of the builds that it ran"
    want = {"kernel": "kernel"}
    if sentry_role is not None:
        want.update(sentry=sentry_role, fuzzer="fuzzer", oci=oci_role)
    for name in need:
        if name in want and name not in got:
            return f"no digest of its {name}"
    for name, role in want.items():
        if name not in got:
            continue
        if role not in inputs:
            return f"the inputs name no {role}"
        if got[name] != inputs[role][0]:
            return f"its {name} {got[name][:16]} is not the {role} of the inputs, {inputs[role][0][:16]}"
    return None


def ran(run_dir, inputs, sentry_role, need=("kernel", "sentry"), oci_role="oci"):
    """(why, notes): why the run does not count, or None."""
    found = faults(run_dir)
    if found:
        return "the guest's kernel reported a fault", found
    why = ended(run_dir) or builds(run_dir, inputs, sentry_role, need, oci_role)
    return why, []


def whole(run_dir, name, what):   # the filter run.sh left in init/NAME, empty for a whole run
    limit = read(os.path.join(run_dir, "init", name)).strip()
    return (f"the run was limited to the {what} that match {limit!r}: a part runs them all" if limit else None), []


def results(path, inputs, role, kind):
    """Why a native or reference results file does not count, or None."""
    if not os.path.isfile(path):
        return f"no {kind} results: {path}"
    res = os.path.dirname(os.path.abspath(path))
    run_dir = os.path.dirname(res)
    if os.path.basename(res) == "res" and os.path.isfile(os.path.join(run_dir, "run.log")):
        why, _ = ran(run_dir, inputs, role)
        if why:
            return f"the {kind} run {run_dir}: {why}"
    return None


def statuses(tsv):
    out = {}
    with open(tsv, newline="", encoding="utf-8", errors="replace") as f:
        for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            if len(row) >= 3:
                out[(row[0], row[1])] = (row[2], len(row) > 4 and row[4] == "skip")
    return out


def failing(tsv):   # what a reference "fails": a status other than 0, or a skip
    out = set()
    with open(tsv, newline="", encoding="utf-8", errors="replace") as f:
        for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            if len(row) >= 3 and (row[2] != "0" or (len(row) > 4 and row[4] == "skip")):
                out.add((row[0], row[1]))
    return out


def held(found, reference):
    if reference is None:
        return found, []
    ref = failing(reference)
    return [k for k in found if k[:2] not in ref], [k for k in found if k[:2] in ref]


def regressions(lines):
    out = []
    for line in lines:
        if not line.startswith("REGRESSION"):
            continue
        m = REGRESSION.match(line)
        out.append(m.groups() if m else ("?", line, "a line the gate does not read"))
    return out


def suite(part, code, lines, reference, detail, report):
    found = regressions(lines)
    if code not in (0, 1) or (code == 1) != bool(found):
        last = lines[-1] if lines else "no output"
        return report(part, False, f"its gate exited with {code} and named {len(found)} regressions: {last}")
    new, old = held(found, reference)
    return report(part, not new, detail, new, old)


def broken_native(native, sentry):
    nat, sen = statuses(native), statuses(sentry)      # {(g, c): (status_str, skipped)}
    only = sum(1 for k, (status, _) in nat.items()
               if status != "0" and k in sen and sen[k] == ("0", False))
    if only > NATIVE_ONLY_MIN and only > NATIVE_ONLY * len(nat):
        return (f"the native run fails {only} of {len(nat)} cases that pass in the sentry, "
                f"more than {NATIVE_ONLY:.0%}: its guest broke for the cases after one; run it again")
    return None


def count_lines(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return sum(1 for line in f if line.strip())


# ---------------------------------------------------------------- the parts


def gvisor(gate, inputs, run, baseline, reference):
    part = "gvisor"
    why, notes = ran(run, inputs, "gvisor-sentry")
    if why:
        return gate.report(part, False, why, notes=notes)
    sentry = os.path.join(run, "res", "sentry.tsv")
    if not os.path.isfile(sentry):
        return gate.report(part, False, f"no results: {sentry}")
    why, _ = whole(run, "binaries", "binaries")
    why = why or results(baseline, inputs, None, "native")
    if not why and reference:
        why = results(reference, inputs, "reference-gvisor-sentry", "reference")
    why = why or broken_native(baseline, sentry)
    if why:
        return gate.report(part, False, why)
    here = os.path.join(HERE, "sentry-syscall-tests")
    code, lines = compare(os.path.join(here, "compare.py"), baseline, sentry, os.path.join(here, "known-failures.tsv"))
    return suite(part, code, lines, reference, f"{count_lines(sentry)} cases", gate.report)


def runtime(gate, inputs, name, run, native, reference):
    part = f"runtime {name}"
    why, notes = ran(run, inputs, "sentry")
    if why:
        return gate.report(part, False, why, notes=notes)
    sentry = os.path.join(run, "res", "sentry.tsv")
    if not os.path.isfile(sentry):
        return gate.report(part, False, f"no results: {sentry}")
    why, _ = whole(run, "tests", "tests")
    why = why or results(native, inputs, None, "native")
    if not why and reference:
        why = results(reference, inputs, "reference-sentry", "reference")
    why = why or broken_native(native, sentry)
    if why:
        return gate.report(part, False, why)
    code, lines = compare(os.path.join(HERE, "sentry-runtime-tests", "gate.py"), native, sentry)
    return suite(part, code, lines, reference, f"{count_lines(sentry)} tests", gate.report)


def md5_held(run_dir, inputs):
    words = meta(run_dir).get("sentry_md5")
    want = inputs.get("sentry", (None, None))[1]
    if words is None or len(words) != 1 or words[0] != want:
        got = " ".join(words) if words else "nothing"
        return f"res/meta names sentry_md5 {got}, not the MD5 of the inputs' sentry, {want}"
    return None


def census_lines(lines):
    """(bad lines, notes, {name: verdict}) of the census comparison's lines.

    A line is bad where the word REGRESSION stands in it with a space or a line's end on each side,
    on any line but the summary (`workloads N, ...`), a note's line among them: a bad workload line
    gives its workload's name, a bad note its own text. Verdicts and the flaky and no-answer notes
    come from the workload lines alone (not indented, not the title)."""
    names, notes, verdicts = [], [], {}
    for line in lines:
        if not line.strip() or line.startswith("workloads"):
            continue
        words = line.split()
        verdict = not line.startswith(" ") and not line.startswith("workload") and len(words) >= 2
        if verdict:
            verdicts[words[0]] = words[1]
        if CENSUS_BAD.search(line):
            names.append(words[0] if verdict else line.strip())
        elif verdict and words[1] == "flaky":
            notes.append(f"flaky: {words[0]} ({' '.join(words[2:])})")
        elif verdict and words[1] == "native-fail":
            notes.append(f"no answer: {words[0]} ({' '.join(words[2:])})")
    return names, notes, verdicts


def census(gate, inputs, run, kind, part):
    why, notes = ran(run, inputs, "sentry", need=("kernel", "sentry", "fuzzer"))
    if why:
        return gate.report(part, False, why, notes=notes)
    table = os.path.join(run, "res", "results.tsv")
    if not os.path.isfile(table):
        return gate.report(part, False, f"no results: {table}")
    why = md5_held(run, inputs)
    if why:
        return gate.report(part, False, why)
    here = os.path.join(HERE, "sentry-census")
    code, lines = compare(os.path.join(here, "compare.py"), os.path.join(run, "res"),
                          os.path.join(here, "known-differences.tsv"))
    summary = SUMMARY.search("\n".join(lines))
    if not summary:
        last = lines[-1] if lines else "no output"
        return gate.report(part, False, f"the census's gate printed no summary (exit {code}): {last}")
    count, regressed = int(summary.group(1)), int(summary.group(2))
    names, notes, _ = census_lines(lines)
    new = [("census", n, None) for n in names]
    every = workloads()
    info = meta(run)
    recorded = rows(table)
    if kind == "one-user":
        mine = {n: h for n, h in every.items() if "user=root" not in h.split()}
        with_sentry = {r[0] for r in recorded if len(r) > 1 and r[1] == "sentry"}
        missing = sorted(n for n, h in mine.items() if "sentry" in modes(h) and n not in with_sentry)
        checked = 0
        for path in glob.glob(os.path.join(run, "res", "out", "*.sentry.*.identity")):
            last = read(path).strip().splitlines()
            checked += bool(last) and last[-1].strip() == "ok"
        alone = info.get("one_user") == ["yes"]
        detail = f"{count} workloads" + (f", missing {' '.join(missing)}" if missing else "")
        detail += (f"; the sentry was the tenant's user with no capability in {checked} runs" if checked
                   else "; no run checked the sentry's identity")
        if not alone:
            detail = "res/meta does not say one_user yes; " + detail
        ok = code == 0 and regressed == 0 and not names and not missing and checked > 0 and alone
        return gate.report(part, ok, detail, new, notes=notes)
    want = {"fuzz"} if kind == "fuzz" else set(every)
    listed = set(info.get("workloads", []))
    answered = {r[0] for r in recorded}
    missing = sorted(want - listed)
    extra = sorted(listed - want) if kind == "fuzz" else []
    unanswered = sorted(listed - answered)
    seconds = info.get("fuzz_seconds", [None])[0]
    seconds = int(seconds) if seconds is not None and seconds.isdigit() else None
    outputs = sorted(glob.glob(os.path.join(run, "res", "out", "fuzz.sentry.*.out")))
    text = read(outputs[0]).splitlines() if outputs else []
    fuzz = next((line.strip() for line in text if line.startswith("fuzz: finished")), "")
    first = text[0].strip() if text else ""
    seeded = re.fullmatch(FUZZ_FIRST[kind], first) is not None
    detail = f"{count} workloads"
    detail += f", missing {' '.join(missing)}" if missing else ""
    detail += f", more than the fuzz: {' '.join(extra)}" if extra else ""
    detail += f", no result of {' '.join(unanswered)}" if unanswered else ""
    detail += f"; {fuzz}" if fuzz else "; the fuzz did not end"
    if seconds is None or seconds < FUZZ_SECONDS:
        detail += f"; the fuzz had {'no recorded' if seconds is None else seconds} seconds, not {FUZZ_SECONDS}"
    if not seeded:
        detail += f"; the fuzz's first line is '{first}', not '{FUZZ_FIRST[kind]}'"
    ok = (code == 0 and regressed == 0 and not names and not missing and not extra and not unanswered
          and bool(fuzz) and seconds is not None and seconds >= FUZZ_SECONDS and seeded)
    return gate.report(part, ok, detail, new, notes=notes)


def census_soak(gate, inputs, run):
    part = "census-soak"
    why, notes = ran(run, inputs, "sentry")
    if why:
        return gate.report(part, False, why, notes=notes)
    table = os.path.join(run, "res", "results.tsv")
    if not os.path.isfile(table):
        return gate.report(part, False, f"no results: {table}")
    why = md5_held(run, inputs)
    if why:
        return gate.report(part, False, why)
    info = meta(run)
    listed = info.get("workloads", [])
    rounds = info.get("rounds", ["0"])[0]
    rounds = int(rounds) if rounds.isdigit() else 0
    if not listed or rounds < 2:
        return gate.report(part, False, f"res/meta names {len(listed)} workloads and {rounds} rounds: no soak")
    recorded = rows(table)
    every = workloads()
    short = []
    for name in listed:
        for mode in modes(every.get(name, "")):
            if sum(1 for r in recorded if len(r) > 1 and r[0] == name and r[1] == mode) < rounds:
                short.append(name)
                break
    here = os.path.join(HERE, "sentry-census")
    code, lines = compare(os.path.join(here, "compare.py"), os.path.join(run, "res"),
                          os.path.join(here, "known-differences.tsv"))
    _, _, verdicts = census_lines(lines)
    bad = [n for n in listed if verdicts.get(n) != "pass"]
    new = [("census-soak", n, verdicts.get(n, "no verdict")) for n in bad]
    notes = [line.strip() for line in lines if line.startswith("    ")][:20] if bad else []
    detail = f"{len(listed)} workloads, {rounds} rounds each: {' '.join(listed)}"
    detail += f"; fewer rounds of {' '.join(short)}" if short else ""
    ok = code == 0 and not bad and not short
    if code not in (0, 1):
        detail += f"; its gate exited with {code}"
    return gate.report(part, ok, detail, new, notes=["    " + n for n in notes])


def lock_order(gate, inputs, paths):
    part = "lock-order"
    if not paths:
        return gate.report(part, False, "not run")
    for path in paths:
        if os.path.isdir(path):
            run = path
        else:
            res = os.path.dirname(os.path.abspath(path))
            run = os.path.dirname(res)
            if os.path.basename(res) != "res" or not os.path.isfile(os.path.join(run, "run.log")):
                return gate.report(part, False, f"{path} lies in no run directory: its build is unknown")
        why, notes = ran(run, inputs, "lock-order-sentry")
        if why:
            return gate.report(part, False, f"{run}: {why}", notes=notes)
    code, lines = compare(os.path.join(HERE, "sentry-lock-order.py"), *paths)
    detail = next((line for line in lines if line.startswith("orders ")), "no order was read")
    others = [line for line in lines if not line.startswith("orders ")] if code != 0 else []
    return gate.report(part, code == 0, detail, notes=others)


def agent_drills(gate, inputs, run):
    part = "agent-drills"
    why, notes = ran(run, inputs, "sentry", need=("kernel", "sentry", "oci"), oci_role="agent-drills")
    if why:
        return gate.report(part, False, why, notes=notes)
    table = os.path.join(run, "res", "results.tsv")
    if not os.path.isfile(table):
        return gate.report(part, False, f"no results: {table}")
    mine = [r for r in rows(table) if r[0] == "agent-drill"]
    outputs = sorted(glob.glob(os.path.join(run, "res", "out", "agent-drill.native.*.out")))
    text = read(outputs[0]).splitlines() if outputs else []
    drills = sum(1 for line in text if line.startswith("=== "))
    passed = sum(1 for line in text if "DRILL PASSES" in line)
    statuses_ = [line.strip() for line in text if line.startswith("status ") and line.strip() != "status 0"][:5]
    ok = bool(mine) and all(len(r) > 3 and r[3] == "0" for r in mine) and drills > 0 and passed == drills
    detail = f"{passed} of {drills} drills pass" + ("" if mine else "; the results hold no agent-drill")
    return gate.report(part, ok, detail, notes=statuses_)


# ---------------------------------------------------------------- the command


def runtime_arg(text):
    """(name, run, native, reference, why): why the text is no NAME=RUN_DIR,NATIVE_TSV[,REFERENCE_TSV]
    of a runtime, or None. A bad one is a FAIL of its part, not a usage error."""
    name, _, rest = text.partition("=")
    paths = rest.split(",")
    if name not in RUNTIMES or len(paths) not in (2, 3) or not all(paths):
        return name, None, None, None, (f"{text!r} is not NAME=RUN_DIR,NATIVE_TSV[,REFERENCE_TSV] "
                                        f"with NAME one of {', '.join(RUNTIMES)}")
    return name, paths[0], paths[1], paths[2] if len(paths) == 3 else None, None


def parser():
    p = argparse.ArgumentParser(prog="sentry-regression-gate.py", description=__doc__.split("\n")[0])
    p.add_argument("--inputs", required=True)
    p.add_argument("--gvisor", required=True)
    p.add_argument("--gvisor-baseline", required=True)
    p.add_argument("--gvisor-reference")
    p.add_argument("--census", required=True)
    p.add_argument("--census-fuzz", required=True)
    p.add_argument("--census-one-user", required=True)
    p.add_argument("--census-soak")
    p.add_argument("--runtime", action="append", default=[])
    p.add_argument("--lock-order", action="append", default=[])
    p.add_argument("--agent-drills", required=True)
    p.add_argument("--ran-again", default="")
    p.add_argument("--gate-before")
    return p


def main(argv, out=None):
    args = parser().parse_args(argv)
    gate = Gate(out or sys.stdout)
    try:
        inputs = read_inputs(args.inputs)
    except OSError as error:
        inputs = {}
        gate.report("inputs", False, f"{args.inputs}: {error.strerror}")
    else:
        missing = [r for r in ROLES if r not in inputs]
        if missing:
            gate.report("inputs", False, f"{args.inputs} names no {', '.join(missing)} with a whole SHA-256 and MD5")
        else:
            gate.report("inputs", True, ", ".join(f"{r} {inputs[r][0][:16]}" for r in ROLES))
    gvisor(gate, inputs, args.gvisor, args.gvisor_baseline, args.gvisor_reference)
    census(gate, inputs, args.census, "all", "census")
    census(gate, inputs, args.census_fuzz, "fuzz", "census-fuzz")
    census(gate, inputs, args.census_one_user, "one-user", "census-one-user")
    if args.census_soak:
        census_soak(gate, inputs, args.census_soak)
    runtimes = [runtime_arg(text) for text in args.runtime]
    given = {r[0] for r in runtimes}
    for name in RUNTIMES:
        if name not in given:
            gate.report(f"runtime {name}", False, "not run")
    for name, run, native, reference, why in runtimes:
        if why:
            gate.report(f"runtime {name}".rstrip(), False, why)
        else:
            runtime(gate, inputs, name, run, native, reference)
    lock_order(gate, inputs, args.lock_order)
    agent_drills(gate, inputs, args.agent_drills)
    if args.ran_again.split():
        gate.say(f"{'note':<5} ran again with the same builds: {' '.join(args.ran_again.split())}; "
                 f"the gate of the runs before: {args.gate_before or 'not kept'}")
    gate.say("SENTRY REGRESSION FAILS" if gate.failed else "SENTRY REGRESSION PASSES")
    return 1 if gate.failed else 0


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.exit(main(sys.argv[1:]))

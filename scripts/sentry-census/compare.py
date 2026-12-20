#!/usr/bin/env python3
"""The census gate: one verdict per workload of a run, and exit 1 on any REGRESSION.

Usage:
    compare.py RES_DIR [KNOWN_DIFFERENCES]

RES_DIR is a run's results directory (results.tsv, out/*.out, out/*.usage). KNOWN_DIFFERENCES is
`workload<TAB>expression<TAB>reason` lines (default: known-differences.tsv beside this script); a
changed output line that an expression of its workload matches (re.search, without the diff sign)
is excused on either side.

Verdicts: pass (the sentry passed every round, its output matched native where compared, its use
stayed steady where checked), flaky (the sentry passed in some rounds only), REGRESSION, and
native-fail (neither mode ever passed: no answer). A workload whose header allows only native runs
is judged on them alone. Exit 0 with no regression, 1 with one or on a malformed input, 2 on usage
or an empty results.tsv.
"""

import difflib
import math
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
MAX_DIFFERENCES = 20
MAX_NOTE_LINES = 8
MAX_LINE = 200

STEADY_FDS = 2
STEADY_THREADS = 8
STEADY_RSS_KIB = 8192
STEADY_HELD_KIB_A_CYCLE = 512
STEADY_AVAIL_KIB_A_CYCLE = 32768
STEADY_MARKS = 8
STEADY_SLOPE_MARKS = 6

# The columns of a usage sample.
MARK, PROCS, FDS, THREADS, RSS, AVAIL, HELD = range(7)


class Refusal(Exception):
    pass


def header(path, key):
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            for line in handle:
                if line.startswith("# census:"):
                    m = re.search(r"\b%s=(\S+)" % re.escape(key), line)
                    return m.group(1) if m else None
    except OSError:
        return None
    return None


def modes_of(name, res):
    """The modes a workload's header allows: its script in w/ beside this file, else the run's staged
    copy (an --extra workload); with neither, both."""
    for path in (os.path.join(HERE, "w", name + ".sh"),
                 os.path.join(os.path.dirname(os.path.abspath(res)), "init", "sentry", "w", name + ".sh")):
        if os.path.exists(path):
            modes = header(path, "modes")
            return modes.split(",") if modes else ["native", "sentry"]
    return ["native", "sentry"]


def load_known(path):
    allowed = {}
    with open(path, encoding="utf-8") as handle:
        for number, line in enumerate(handle, 1):
            line = line.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) < 3 or not fields[2].strip():
                raise Refusal("%s:%d: a known difference needs a workload, an expression and a reason: %s"
                              % (path, number, line))
            try:
                allowed.setdefault(fields[0], []).append(re.compile(fields[1]))
            except re.error as e:
                raise Refusal("%s:%d: a bad expression: %s" % (path, number, e))
    return allowed


def load_results(path):
    """Rows of results.tsv: name, mode, round, status, seconds, compare and an optional steady."""
    rows = []
    with open(path, encoding="utf-8", errors="replace") as handle:
        for number, line in enumerate(handle, 1):
            fields = line.rstrip("\n").split("\t")
            try:
                if len(fields) < 6:
                    raise ValueError
                name, mode, rnd, status, seconds, compare = fields[:6]
                row = {"name": name, "mode": mode, "round": int(rnd), "status": int(status),
                       "seconds": float(seconds), "compare": compare,
                       "steady": fields[6] if len(fields) > 6 else "-"}
                if not math.isfinite(row["seconds"]):
                    raise ValueError
                rows.append(row)
            except ValueError:
                raise Refusal("%s:%d: a result needs a name, a mode, a whole round, a whole status, the "
                              "seconds and a comparison, tab separated: %r" % (path, number, line.rstrip("\n")))
    return rows


def lines_of(res, name, mode, rnd):
    path = os.path.join(res, "out", "%s.%s.%d.out" % (name, mode, rnd))
    try:
        with open(path, "rb") as handle:
            return handle.read().decode("utf-8", "replace").splitlines()
    except OSError:
        return None


def changed(a, b, patterns):
    """The "-" and "+" lines of a diff of a and b with no context that no pattern excuses."""
    out = []
    for line in difflib.unified_diff(a, b, n=0, lineterm=""):
        if line.startswith(("---", "+++", "@@")):
            continue
        if line[:1] in ("+", "-") and not any(p.search(line[1:]) for p in patterns):
            out.append(line)
    return out


def cut(lines, count):
    return [line[:MAX_LINE] for line in lines[:count]]


def usage_rows(res, name, mode, rnd):
    """Samples `mark processes fds threads rss_kib avail_kib [held_kib]`, tab separated."""
    path = os.path.join(res, "out", "%s.%s.%d.usage" % (name, mode, rnd))
    rows = []
    try:
        with open(path) as handle:
            for line in handle:
                fields = line.rstrip("\n").split("\t")
                if len(fields) < 6:
                    continue
                try:
                    rows.append([fields[0]] + [int(x) for x in fields[1:]])
                except ValueError:
                    continue
    except OSError:
        return []
    return rows


def marks(rows):
    """The last sample of each numbered mark, in mark order."""
    last = {}
    for row in rows:
        if row[MARK].isdigit():
            last[int(row[MARK])] = row
    return [last[k] for k in sorted(last)]


def slope(rows, i):
    """The least-squares slope of column i against the mark number."""
    xs = [int(r[MARK]) for r in rows]
    ys = [r[i] for r in rows]
    mx, my = sum(xs) / len(xs), sum(ys) / len(ys)
    den = sum((x - mx) ** 2 for x in xs)
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den else 0.0


def steady_notes(res, name, rnd):
    """Why the sentry's use of the guest in round rnd did not stay level; [] when it did."""
    sentry = marks(usage_rows(res, name, "sentry", rnd))
    native = marks(usage_rows(res, name, "native", rnd))
    rest, native_rest = sentry[2:], native[2:]
    notes = []
    if len(sentry) < STEADY_MARKS:
        notes.append("the sentry's run has %d marks; a steady check needs %d or more" % (len(sentry), STEADY_MARKS))
    if len(native_rest) < STEADY_SLOPE_MARKS:
        notes.append("the native run has %d marks from the third on; the slopes need %d"
                     % (len(native_rest), STEADY_SLOPE_MARKS))
    if any(len(r) <= HELD for r in rest + native_rest):
        notes.append("a run has a mark with no sample of its cgroup")
    if notes:
        return notes
    base, last = rest[0], rest[-1]
    for i, what, allowed in ((FDS, "descriptors", STEADY_FDS), (THREADS, "threads", STEADY_THREADS),
                             (RSS, "resident KiB", STEADY_RSS_KIB + base[RSS] // 10)):
        if last[i] - base[i] > allowed:
            notes.append("%s grew from %d at mark %s to %d at mark %s (allowed %d)"
                         % (what, base[i], base[MARK], last[i], last[MARK], allowed))
    held, native_held = slope(rest, HELD), slope(native_rest, HELD)
    if held - max(native_held, 0) > STEADY_HELD_KIB_A_CYCLE:
        notes.append("the memory that the run's cgroup holds grew by %.0f KiB a cycle from mark %s to mark %s, "
                     "natively by %.0f (allowed %d over native)"
                     % (held, base[MARK], last[MARK], native_held, STEADY_HELD_KIB_A_CYCLE))
    fell, native_fell = -slope(rest, AVAIL), -slope(native_rest, AVAIL)
    if fell - max(native_fell, 0) > STEADY_AVAIL_KIB_A_CYCLE:
        notes.append("the guest's available memory fell by %.0f KiB a cycle from mark %s to mark %s, "
                     "natively by %.0f (allowed %d over native)"
                     % (fell, base[MARK], last[MARK], native_fell, STEADY_AVAIL_KIB_A_CYCLE))
    return notes


def peak_note(res, name, rnd, prefix):
    rows = usage_rows(res, name, "sentry", rnd)
    if not rows:
        return None
    return "%ssentry peak: %d descriptors, %d threads, %d MiB resident" % (
        prefix, max(r[FDS] for r in rows), max(r[THREADS] for r in rows), max(r[RSS] for r in rows) >> 10)


def unsteady_native(res, name, runs, patterns):
    """The first native round that passed against each later one that passed, to the first that differs."""
    passed = sorted({r["round"] for r in runs if r["mode"] == "native" and r["status"] == 0})
    if len(passed) < 2:
        return []
    first = lines_of(res, name, "native", passed[0])
    if first is None:
        return []
    for n in passed[1:]:
        other = lines_of(res, name, "native", n)
        if other is None:
            continue
        moved = changed(first, other, patterns)
        if moved:
            return (["the native output of round %d differs from that of round %d: "
                     "the workload's own output is not steady:" % (n, passed[0])] + cut(moved, MAX_NOTE_LINES))
    return []


def judge(res, rows, allowed):
    order, by_name = [], {}
    for row in rows:
        if row["name"] not in by_name:
            order.append(row["name"])
        by_name.setdefault(row["name"], []).append(row)
    regressions = 0
    report = ["%-16s %-12s %s" % ("workload", "verdict", "runs (mode round: status seconds)")]
    for name in order:
        runs = by_name[name]
        native = [r["status"] == 0 for r in runs if r["mode"] == "native"]
        sentry = [r["status"] == 0 for r in runs if r["mode"] == "sentry"]
        compare, steady = runs[-1]["compare"], runs[-1]["steady"]
        patterns = allowed.get(name, [])
        notes = []
        if modes_of(name, res) == ["native"]:
            verdict = "pass" if native and all(native) else "REGRESSION"  # probes sentries from outside
        elif sentry and all(sentry):
            verdict = "pass"
        elif any(sentry):
            verdict = "flaky"
        elif not native or any(native):
            verdict = "REGRESSION"  # sentry-only workloads land here when they fail
        else:
            verdict = "native-fail"  # neither mode ever passed: no answer
        both = sorted({r["round"] for r in runs if r["mode"] == "native"}
                      & {r["round"] for r in runs if r["mode"] == "sentry"})
        if compare == "output" and verdict in ("pass", "flaky"):
            for n in both:
                a, b = lines_of(res, name, "native", n), lines_of(res, name, "sentry", n)
                if a is None or b is None:
                    verdict = "REGRESSION"
                    notes.append("round %d: an output is missing" % n)
                    continue
                diff = changed(a, b, patterns)
                if diff:
                    verdict = "REGRESSION"
                    notes.append("round %d: the output differs from the native one:" % n)
                    notes += cut(diff, MAX_DIFFERENCES)
        if steady == "steady" and verdict in ("pass", "flaky"):
            for n in sorted({r["round"] for r in runs if r["mode"] == "sentry" and r["status"] == 0}):
                grew = steady_notes(res, name, n)
                if grew:
                    verdict = "REGRESSION"
                    notes.append("round %d: the sentry's use of the guest grew between marks:" % n)
                    notes += grew
        if compare == "output":
            notes += unsteady_native(res, name, runs, patterns)
        rounds = sorted({r["round"] for r in runs})
        for n in sorted({r["round"] for r in runs if r["mode"] == "sentry"}):
            note = peak_note(res, name, n, "round %d: " % n if len(rounds) > 1 else "")
            if note:
                notes.append(note)
        if verdict == "REGRESSION":
            regressions += 1
        cells = " ".join("%s%d:%d %ds" % (r["mode"][0], r["round"], r["status"], round(r["seconds"]))
                         for r in sorted(runs, key=lambda r: (r["round"], r["mode"])))
        report.append("%-16s %-12s %s" % (name, verdict, cells))
        report += ["    " + note for note in notes]
    report.append("workloads %d, regressions %d" % (len(order), regressions))
    return report, regressions


def main(argv):
    if len(argv) not in (2, 3) or argv[1] in ("-h", "--help"):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    res = argv[1]
    known = argv[2] if len(argv) == 3 else os.path.join(HERE, "known-differences.tsv")
    path = os.path.join(res, "results.tsv")
    try:
        allowed = load_known(known)
    except (Refusal, OSError) as e:
        print("compare.py: %s" % e, file=sys.stderr)
        return 1
    try:
        rows = load_results(path)
    except Refusal as e:
        print("compare.py: %s" % e, file=sys.stderr)
        return 1
    except OSError as e:
        print("compare.py: %s" % e, file=sys.stderr)
        return 2
    if not rows:
        print("no result in %s" % path, file=sys.stderr)
        return 2
    report, regressions = judge(res, rows, allowed)
    print("\n".join(report))
    return 1 if regressions else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

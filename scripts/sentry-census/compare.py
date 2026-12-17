#!/usr/bin/env python3
"""The census gate: one verdict per workload of a run, and exit 1 on any REGRESSION.

Usage:
    compare.py RES_DIR [KNOWN_DIFFERENCES]

RES_DIR is a run's results directory (results.tsv, out/*.out, out/*.usage). KNOWN_DIFFERENCES is
`workload<TAB>regex<TAB>reason` lines (default: known-differences.tsv beside this script); a changed
output line that an expression of its workload matches (re.search, without the diff sign) is excused
on either side.

Verdicts: pass (the sentry passed every round, its output matched native where compared, its use
stayed steady where checked), flaky (the sentry passed in some rounds only), REGRESSION, and
native-fail (neither mode ever passed: no answer). A workload whose header allows only one mode is
judged on that mode alone. Exit 0 with no regression, 1 with one, 2 on usage or an empty results.tsv.
"""

import difflib
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
MAX_DIFFERENCES = 20
MAX_NOTE_LINES = 8

STEADY_FDS = 2
STEADY_THREADS = 8
STEADY_RSS_KIB = 8 << 10
STEADY_HELD_KIB_A_CYCLE = 512
STEADY_AVAIL_KIB_A_CYCLE = 32 << 10
STEADY_MARKS = 8
STEADY_SLOPE_MARKS = 6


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


def modes_of(name, res, ran):
    """The modes a workload's header allows: its script in w/ beside this file, else the run's staged
    copy (an --extra workload), else the modes that ran."""
    for path in (os.path.join(HERE, "w", name + ".sh"),
                 os.path.join(os.path.dirname(os.path.abspath(res)), "init", "sentry", "w", name + ".sh")):
        if os.path.exists(path):
            modes = header(path, "modes")
            return modes.split(",") if modes else ["native", "sentry"]
    if ran and all(m == "native" for m in ran):
        return ["native"]
    if ran and all(m == "sentry" for m in ran):
        return ["sentry"]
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
                raise Refusal("%s:%d: a known difference needs a workload, an expression and a reason" % (path, number))
            try:
                allowed.setdefault(fields[0], []).append(re.compile(fields[1]))
            except re.error as e:
                raise Refusal("%s:%d: a bad expression: %s" % (path, number, e))
    return allowed


def load_results(path):
    """Rows of results.tsv: 7 fields, or 6 for a run made before the usage column."""
    rows = []
    with open(path, encoding="utf-8", errors="replace") as handle:
        for line in handle:
            fields = line.rstrip("\n").split("\t")
            if len(fields) < 6:
                continue
            name, mode, rnd, status, seconds, compare = fields[:6]
            steady = fields[6] if len(fields) > 6 else "-"
            try:
                rows.append({"name": name, "mode": mode, "round": int(rnd), "status": int(status),
                             "seconds": seconds, "compare": compare, "steady": steady})
            except ValueError:
                continue
    return rows


def lines_of(res, name, mode, rnd):
    path = os.path.join(res, "out", "%s.%s.%d.out" % (name, mode, rnd))
    try:
        with open(path, "rb") as handle:
            return handle.read().decode("utf-8", "replace").splitlines()
    except OSError:
        return None


def changed(a, b):
    for line in difflib.unified_diff(a, b, n=0, lineterm=""):
        if line.startswith(("---", "+++", "@@")):
            continue
        if line[:1] in ("+", "-"):
            yield line


def output_differences(res, name, rnd, allowed):
    native, sentry = lines_of(res, name, "native", rnd), lines_of(res, name, "sentry", rnd)
    if native is None or sentry is None:
        return ["round %d: an output is missing" % rnd]
    patterns = allowed.get(name, [])
    return [line for line in changed(native, sentry) if not any(p.search(line[1:]) for p in patterns)]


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
        return None
    return rows


def marks(rows):
    """The last sample of each numbered mark, in mark order."""
    last = {}
    for row in rows or []:
        if row[0].isdigit():
            last[int(row[0])] = row
    return [last[k] for k in sorted(last)]


def slope(rows, i):
    xs = [int(r[0]) for r in rows]
    ys = [r[i] for r in rows]
    mx, my = sum(xs) / len(xs), sum(ys) / len(ys)
    den = sum((x - mx) ** 2 for x in xs)
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den else 0.0


def steady_growth(res, name, rnd):
    """Why the sentry's use in round rnd did not stay level; [] when it did."""
    sentry = marks(usage_rows(res, name, "sentry", rnd))
    native = marks(usage_rows(res, name, "native", rnd))
    if len(sentry) < STEADY_MARKS:
        return ["round %d: the sentry run has %d numbered marks, fewer than %d" % (rnd, len(sentry), STEADY_MARKS)]
    rest, native_rest = sentry[2:], native[2:]
    if len(native_rest) < STEADY_SLOPE_MARKS:
        return ["round %d: the native run has %d marks from the third on, fewer than %d" % (
            rnd, len(native_rest), STEADY_SLOPE_MARKS)]
    if any(len(r) < 7 for r in rest + native_rest):
        return ["round %d: a mark from the third on has no cgroup sample" % rnd]
    problems = []
    base, last = sentry[2], sentry[-1]
    for i, what, allowed in ((2, "descriptors", STEADY_FDS), (3, "threads", STEADY_THREADS),
                             (4, "resident KiB", STEADY_RSS_KIB + base[4] // 10)):
        if last[i] - base[i] > allowed:
            problems.append("round %d: the sentry's %s grew from %d at mark %s to %d at mark %s (at most %d)" % (
                rnd, what, base[i], base[0], last[i], last[0], allowed))
    for i, what, allowed, sign in ((6, "held", STEADY_HELD_KIB_A_CYCLE, 1),
                                   (5, "available", STEADY_AVAIL_KIB_A_CYCLE, -1)):
        grew, native_grew = sign * slope(rest, i), sign * slope(native_rest, i)
        if grew - max(native_grew, 0) > allowed:
            problems.append("round %d: %s memory moved %.0f KiB a cycle against native's %.0f (at most %d more)" % (
                rnd, what, grew, native_grew, allowed))
    return problems


def peak_note(res, name, rnd):
    rows = usage_rows(res, name, "sentry", rnd)
    if not rows:
        return None
    return "round %d: sentry peak: %d descriptors, %d threads, %d MiB resident" % (
        rnd, max(r[2] for r in rows), max(r[3] for r in rows), max(r[4] for r in rows) // 1024)


def unsteady_native(res, name, runs):
    """The first later native round whose output differs from the first native round that passed."""
    passed = sorted(r["round"] for r in runs if r["mode"] == "native" and r["status"] == 0)
    native_rounds = sorted({r["round"] for r in runs if r["mode"] == "native"})
    if not passed or len(native_rounds) < 2:
        return []
    first = lines_of(res, name, "native", passed[0])
    for n in native_rounds:
        if n == passed[0]:
            continue
        other = lines_of(res, name, "native", n)
        if first is None or other is None:
            continue
        moved = list(changed(first, other))
        if moved:
            return (["the native output of round %d differs from that of round %d: "
                     "the workload's own output is not steady:" % (n, passed[0])]
                    + ["  " + line for line in moved[:MAX_NOTE_LINES]])
    return []


def judge(res, rows, allowed):
    order, by_name = [], {}
    for row in rows:
        if row["name"] not in by_name:
            order.append(row["name"])
        by_name.setdefault(row["name"], []).append(row)
    regressions = 0
    report = []
    for name in order:
        runs = by_name[name]
        native = [r["status"] == 0 for r in runs if r["mode"] == "native"]
        sentry = [r["status"] == 0 for r in runs if r["mode"] == "sentry"]
        compare = next((r["compare"] for r in runs), "status")
        steady = next((r["steady"] for r in runs), "-")
        notes = []
        if modes_of(name, res, [r["mode"] for r in runs]) == ["native"]:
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
                diff = output_differences(res, name, n, allowed)
                if diff:
                    verdict = "REGRESSION"
                    notes.append("round %d: %d output lines differ from native:" % (n, len(diff)))
                    notes += ["  " + line for line in diff[:MAX_DIFFERENCES]]
        if steady == "steady" and verdict in ("pass", "flaky"):
            for n in sorted(r["round"] for r in runs if r["mode"] == "sentry" and r["status"] == 0):
                growth = steady_growth(res, name, n)
                if growth:
                    verdict = "REGRESSION"
                    notes += growth
        if compare == "output":
            notes += unsteady_native(res, name, runs)
        for n in sorted({r["round"] for r in runs if r["mode"] == "sentry"}):
            note = peak_note(res, name, n)
            if note:
                notes.append(note)
        if verdict == "REGRESSION":
            regressions += 1
        cells = " ".join("%s%d:%d %ss" % (r["mode"][0], r["round"], r["status"], r["seconds"])
                         for r in sorted(runs, key=lambda r: (r["round"], r["mode"])))
        report.append("%-16s %-12s %s" % (name, verdict, cells))
        report += ["    " + note for note in notes]
    report.append("workloads %d, regressions %d" % (len(order), regressions))
    return report, regressions


def main(argv):
    if len(argv) not in (2, 3) or argv[1] in ("-h", "--help"):
        print("usage: compare.py RES_DIR [KNOWN_DIFFERENCES]", file=sys.stderr)
        return 2
    res = argv[1]
    known = argv[2] if len(argv) == 3 else os.path.join(HERE, "known-differences.tsv")
    try:
        allowed = load_known(known)
    except (Refusal, OSError) as e:
        print("compare.py: %s" % e, file=sys.stderr)
        return 1
    path = os.path.join(res, "results.tsv")
    try:
        rows = load_results(path)
    except OSError as e:
        print("compare.py: %s" % e, file=sys.stderr)
        return 2
    if not rows:
        print("compare.py: %s holds no result" % path, file=sys.stderr)
        return 2
    report, regressions = judge(res, rows, allowed)
    print("\n".join(report))
    return 1 if regressions else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

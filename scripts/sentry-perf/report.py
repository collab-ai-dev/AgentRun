#!/usr/bin/env python3
"""The Markdown report of one or more performance runs.

Usage:
    report.py REPORT_DIR[:LABEL] [REPORT_DIR[:LABEL] ...] > report.md

A run with a label (a control run beside the main one) names its arms `arm@LABEL` and compares
them with `native@LABEL` of its own guest: a ratio never spans two guests. Per case and arm the
value is the median over the measured rounds (warmup rows and rows whose status is not ok are
dropped; nothing else is). A case gets a row, and an arm a column, as soon as any of its rows
exists, failed or warmup included. The slowdown of an arm is a ratio of medians against the run's
base arm (native, else the first arm by rank); above 1 the arm is slower. The report flags noise (a
spread over 10 % gets `*`, a single round `(1)`) and removes nothing: judging a run is the operator's.
"""

import json
import math
import os
import re
import statistics
import sys
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
SPREAD_FLAG = 0.10
RANK = {"native": 0, "sentry": 1, "gvisor": 2, "gvisor_nofp": 3, "sentry_alt": 4, "sentry_ibpb": 5, "sentry_nolocks": 6, "native_now": 7}
FLAGS = ("calibration", "geomean", "more", "client_timeouts")


def spread(values):
    if len(values) < 2:
        return 0.0
    m = statistics.median(values)
    return (max(values) - min(values)) / m if m else 0.0


def slowdown(value, base, better):
    if value is None or base is None or value == 0 or base == 0:
        return None
    return value / base if better == "lower" else base / value


def geomean(values):
    values = [v for v in values if v]
    return math.exp(sum(math.log(v) for v in values) / len(values)) if values else None


def read(path, default=""):
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            return handle.read()
    except OSError:
        return default


def load_json(path, default=None):
    try:
        with open(path) as handle:
            return json.load(handle)
    except (OSError, ValueError):
        return default


def case_flags(path):
    try:
        with open(path, "rb") as handle:
            cases = tomllib.load(handle).get("case", [])
    except (OSError, tomllib.TOMLDecodeError):
        return {}
    return {c["name"]: {k: c[k] for k in ("calibration", "geomean", "more", "client_timeouts", "group") if k in c}
            for c in cases}


def rows_of(directory):
    """The run's own rows: res/results.jsonl, else the RESULT lines of run.log."""
    text = read(os.path.join(directory, "res", "results.jsonl"))
    lines = text.splitlines()
    if not lines:
        lines = [line.split("RESULT ", 1)[1] for line in read(os.path.join(directory, "run.log")).splitlines()
                 if "RESULT {" in line]
    rows = []
    for line in lines:
        try:
            rows.append(json.loads(line))
        except ValueError:
            continue
    return rows


def baseline_rows(directory):
    rows = []
    for line in read(os.path.join(directory, "res", "baseline.jsonl")).splitlines():
        try:
            row = json.loads(line)
        except ValueError:
            continue
        row["from_baseline"] = True
        rows.append(row)
    return rows


def host_samples(directory):
    """[(epoch seconds, ticks)] of QEMU's CPU, and the clock's ticks a second."""
    tck, samples = 100, []
    for line in read(os.path.join(directory, "host-cpu.tsv")).splitlines():
        if line.startswith("#"):
            m = re.search(r"clk_tck (\d+)", line)
            if m:
                tck = int(m.group(1))
            continue
        parts = line.split()
        if len(parts) == 2:
            try:
                samples.append((float(parts[0]), int(parts[1])))
            except ValueError:
                continue
    return samples, tck


def host_cores(windows, samples, tck):
    """Mean host cores of QEMU over the windows; a window with fewer than two samples does not count."""
    used, spent = 0.0, 0.0
    for t0, t1 in windows or []:
        inside = [s for s in samples if t0 <= s[0] <= t1]
        if len(inside) < 2 or inside[-1][0] <= inside[0][0]:
            continue
        dt = inside[-1][0] - inside[0][0]
        used += (inside[-1][1] - inside[0][1]) / tck
        spent += dt
    return used / spent if spent else None


class Run:
    def __init__(self, spec):
        directory, _, label = spec.partition(":")
        self.dir = directory.rstrip("/")
        self.label = label or None
        self.inputs = read(os.path.join(self.dir, "inputs.txt"))
        self.env = load_json(os.path.join(self.dir, "res", "environment.json"), {}) or {}
        self.failed_kept = load_json(os.path.join(self.dir, "res", "baseline-failed.json"), {}) or {}
        self.own = rows_of(self.dir)
        self.kept = baseline_rows(self.dir)
        samples, tck = host_samples(self.dir)
        for row in self.own:
            windows = (row.get("samples") or {}).get("windows")
            if windows and isinstance(windows, list):
                row["host_cores"] = host_cores(windows, samples, tck)
            # An idle row's window, [start, end] in epoch seconds: QEMU's host CPU over it.
            window = row.get("idle_window")
            if isinstance(window, list) and len(window) == 2:
                row["idle_host_cores"] = host_cores([window], samples, tck)
        self.flags = case_flags(os.path.join(HERE, "cases.toml"))
        for path in (os.path.join(self.dir, "init", "bench", "cases.toml"), os.path.join(self.dir, "init", "cases.toml")):
            for name, flags in case_flags(path).items():
                self.flags.setdefault(name, {}).update(flags)

    def key(self, arm):
        return arm if self.label is None else "%s@%s" % (arm, self.label)

    def block(self):
        out = ["```"]
        out.append("run %s%s" % (self.dir, " label " + self.label if self.label else ""))
        out += ["input " + line for line in self.inputs.splitlines()]
        host = read(os.path.join(self.dir, "host.txt")).splitlines()
        out += ["host " + line for line in host if line.split(" ", 1)[0] in
                ("hostname", "host_kernel", "cpu_model", "microcode", "smt_active", "scaling_driver",
                 "scaling_governor", "no_turbo", "transparent_hugepage", "kvm_halt_poll_ns", "qemu")]
        out += ["host CPUs " + line for line in read(os.path.join(self.dir, "cpus.txt")).splitlines()[:2]]
        out.append("qemu " + read(os.path.join(self.dir, "qemu-cmdline.txt")).strip())
        out.append("guest uname " + str(self.env.get("uname", "-")))
        out.append("guest cmdline " + str(self.env.get("cmdline", "-")))
        out.append("runsc " + str(self.env.get("runsc_version", "-")).replace("\n", " "))
        out.append("arms " + ",".join(self.env.get("arms", [])))
        out.append("spectre_v2 " + str((self.env.get("vulnerabilities") or {}).get("spectre_v2", "-")))
        for name in ("host-start.txt", "host-end.txt"):
            text = " ".join(read(os.path.join(self.dir, name)).split())
            out.append("%s %s" % (name[:-4].replace("-", " at "), text or "-"))
        planned = self.env.get("planned")
        rounds = (self.env.get("rounds") or 0) + (self.env.get("warmup") or 0)
        if planned is not None:
            want = planned * rounds
            out.append("results %d of %d%s" % (len(self.own), want, "" if len(self.own) >= want else " INCOMPLETE"))
        else:
            out.append("results %d of ? INCOMPLETE (no environment.json)" % len(self.own))
        if self.kept:
            arms = {}
            for row in self.kept:
                arms.setdefault(row.get("arm"), set()).add(row.get("case"))
            saved = sorted({str((row.get("baseline") or {}).get("saved", "?")) for row in self.kept})
            out.append("from the baseline, another boot: %s (saved %s)" % (
                ", ".join("%s of %d cases" % (a, len(c)) for a, c in sorted(arms.items())), ", ".join(saved)))
        if self.failed_kept:
            out.append("failed in the baseline, not measured again: %s" % ", ".join(
                "%s %s" % (arm, " ".join(sorted(cases))) for arm, cases in sorted(self.failed_kept.items())))
        out.append("```")
        return out


def idle_cpu_us_per_s(row):
    """An idle row's CPU in us a second an instance; an older row has only its percent of one CPU."""
    if row.get("idle_cpu_us_per_s") is not None:
        return row["idle_cpu_us_per_s"]
    if row.get("idle_cpu_pct") is not None and row.get("instances"):
        return row["idle_cpu_pct"] * 1e4 / row["instances"]
    return None


def idle_host_cores(row):
    """QEMU's host CPUs over an idle row's window; a kept row has only its sampled windows."""
    return row.get("idle_host_cores") if row.get("idle_host_cores") is not None else row.get("host_cores")


def failure_detail(row):
    """`server died;`, then the client's error lines (first 120 characters), then the out file or the error."""
    parts = []
    if row.get("server_died"):
        parts.append("server died;")
    if row.get("client_errors"):
        parts.append("; ".join(row["client_errors"])[:120])
    parts.append(str(row.get("out") or row.get("error") or ""))
    return " ".join(p for p in parts if p)


def fmt(value, digits=None):
    if value is None:
        return "-"
    if digits is not None:
        return "%.*f" % (digits, value)
    a = abs(value)
    if a >= 1000:
        return "%.0f" % value
    if a >= 100:
        return "%.1f" % value
    if a >= 1:
        return "%.2f" % value
    return "%.4g" % value


def table(header, rows):
    out = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    out += ["| " + " | ".join(str(c) for c in row) + " |" for row in rows]
    return out


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__, file=sys.stderr)
        return 2
    runs = [Run(spec) for spec in argv[1:]]

    cells = {}  # (case, arm key) -> [values]
    rows_by_cell = {}  # (case, arm key) -> [rows]
    info, flags, failed = {}, {}, []
    arm_keys = []
    for run in runs:
        for name, f in run.flags.items():
            flags.setdefault(name, {}).update(f)
        for row in run.own + run.kept:
            key = run.key(row.get("arm", "?"))
            case = row.get("case")
            info.setdefault(case, {k: row.get(k) for k in ("group", "kind", "metric", "unit", "better")})
            if key not in arm_keys:
                arm_keys.append(key)
            if row.get("warmup"):
                continue
            if row.get("status") != "ok":
                if not row.get("from_baseline"):
                    failed.append((run, row))
                continue
            if row.get("value") is None:
                continue
            cells.setdefault((case, key), []).append(float(row["value"]))
            rows_by_cell.setdefault((case, key), []).append(row)

    def rank(key):
        arm, _, label = key.partition("@")
        labels = [r.label for r in runs]
        return (labels.index(label or None) if (label or None) in labels else 99, RANK.get(arm, 9), arm)

    arm_keys.sort(key=rank)
    order = []
    for run in runs:
        for row in run.own + run.kept:
            if row.get("case") in info and row["case"] not in order:
                order.append(row["case"])
    groups = list(dict.fromkeys(info[c]["group"] for c in order))
    cases = sorted(order, key=lambda c: groups.index(info[c]["group"]))

    def median(case, key):
        values = cells.get((case, key))
        return statistics.median(values) if values else None

    def med_field(case, key, getter):
        values = [v for v in (getter(r) for r in rows_by_cell.get((case, key), [])) if v is not None]
        return statistics.median(values) if values else None

    bases = {}
    for run in runs:
        keys = [k for k in arm_keys if (k.partition("@")[2] or None) == run.label]
        base = run.key("native") if run.key("native") in keys else (keys[0] if keys else None)
        bases[run.label] = (base, keys)

    base_keys = {base for base, _ in bases.values()}
    factors_of = {}
    for case in cases:
        better = info[case].get("better") or "lower"
        for _, (base, keys) in bases.items():
            for key in keys:
                f = slowdown(median(case, key), median(case, base), better) if base else None
                if f is not None:
                    factors_of.setdefault(case, {})[key] = f

    out = ["# Sentry performance comparison", ""]
    for run in runs:
        out += run.block() + [""]

    def cell(case, key):
        values = cells.get((case, key))
        if not values:
            return "-"
        text = fmt(statistics.median(values))
        if len(values) == 1:
            text += " (1)"
        elif spread(values) > SPREAD_FLAG:
            text += " *"
        return text

    def ratio_of(case, a, b):
        fa, fb = factors_of.get(case, {}).get(a), factors_of.get(case, {}).get(b)
        return fa / fb if fa and fb else None

    out += ["## Results", "",
            "Medians over the measured rounds; `*` a spread (max - min) / median over 10 %, `(1)` one round. "
            "`×` is the slowdown against the run's base arm (above 1 slower). `gVisor ÷ sentry` and "
            "`sentry_alt ÷ sentry` divide the two slowdowns (above 1 the first costs more).", ""]
    for group in groups:
        gcases = [c for c in cases if info[c]["group"] == group]
        others = [k for k in arm_keys if k not in base_keys]
        header = ["case", "metric, unit (better)"] + arm_keys + ["%s ×" % k for k in others]
        pairs = []
        for run in runs:
            s, g, a = run.key("sentry"), run.key("gvisor"), run.key("sentry_alt")
            if s in arm_keys and g in arm_keys:
                pairs.append(("gVisor ÷ sentry" + ("@" + run.label if run.label else ""), g, s))
            if s in arm_keys and a in arm_keys:
                pairs.append(("sentry_alt ÷ sentry" + ("@" + run.label if run.label else ""), a, s))
        header += [p[0] for p in pairs]
        body = []
        for case in gcases:
            i = info[case]
            row = [case, "%s, %s (%s)" % (i.get("metric"), i.get("unit"), i.get("better"))]
            row += [cell(case, k) for k in arm_keys]
            row += [fmt(factors_of.get(case, {}).get(k), 3) for k in others]
            row += [fmt(ratio_of(case, a, b), 3) for _, a, b in pairs]
            body.append(row)
        out += ["### %s" % group, ""] + table(header, body) + [""]

    calls = [c for c in cases if info[c]["group"] == "calls"]
    if calls:
        out += ["## calls, by the time past native", "",
                "Median of the arm less native's median, in ns a turn. A turn of a pair or a triple pays two "
                "or three round trips.", ""]
        for run in runs:
            n, s, g = run.key("native"), run.key("sentry"), run.key("gvisor")
            if n not in arm_keys or s not in arm_keys:
                continue
            body = []
            for case in calls:
                mn, ms, mg = median(case, n), median(case, s), median(case, g)
                if mn is None or ms is None:
                    continue
                body.append((ms - mn, [case.replace("call_", "", 1), fmt(mn, 1), fmt(ms, 1), fmt(ms - mn, 1),
                                       fmt(factors_of.get(case, {}).get(s), 3),
                                       fmt(mg - mn, 1) if mg is not None else "-"]))
            body.sort(key=lambda x: -x[0])
            if len(runs) > 1:
                out += ["Run %s:" % (run.label or run.dir), ""]
            out += table(["call", "native ns", "sentry ns", "sentry past native", "sentry ×", "gVisor past native"],
                         [b for _, b in body]) + [""]

    out += ["## Geometric mean of the slowdowns, by group", "",
            "Over the cases of the group that every arm finished and that count in the means; compare only "
            "means of the same n.", ""]
    body = []
    for group in groups:
        for label, (base, keys) in bases.items():
            others = [k for k in keys if k != base]
            if not others:
                continue
            common = [c for c in cases if info[c].get("group", "") == group and flags.get(c, {}).get("geomean", True)
                      and all(factors_of.get(c, {}).get(a) for a in others if a.split("@")[0] != "native_now")]
            if not common:
                continue
            means = []
            for a in others:
                if a.split("@")[0] == "native_now":
                    continue
                means.append("%s %s" % (a, fmt(geomean([factors_of[c].get(a) for c in common]), 3)))
            body.append([group, base, len(common), "; ".join(means)])
    out += table(["group", "against", "n", "geometric means"], body) + [""]
    if any(k.split("@")[0] == "native_now" for k in arm_keys):
        out += ["`native_now ×` is this boot's native against the kept native: by as much as it is off 1, every "
                "ratio against the kept native moves.", ""]
        body = [[c, run_key, fmt(factors_of.get(c, {}).get(run_key), 3)] for c in cases for run_key in arm_keys
                if run_key.split("@")[0] == "native_now" and factors_of.get(c, {}).get(run_key)]
        out += table(["case", "arm", "×"], body) + [""]

    more_rows = []
    for case in cases:
        names = []
        for key in arm_keys:
            for r in rows_by_cell.get((case, key), []):
                for name in (r.get("more") or {}):
                    if name not in names:
                        names.append(name)
        for name in names:
            unit = next((r["more"][name].get("unit") for k in arm_keys for r in rows_by_cell.get((case, k), [])
                         if name in (r.get("more") or {})), "")
            vals = [fmt(med_field(case, k, lambda r, n=name: ((r.get("more") or {}).get(n) or {}).get("value")))
                    for k in arm_keys]
            more_rows.append([case, "%s (%s)" % (name, unit)] + vals)
    if more_rows:
        out += ["## Further figures of the cases", ""] + table(["case", "figure"] + arm_keys, more_rows) + [""]

    timed = [c for c in cases if info[c].get("kind") != "idle"]

    def cores_of(row):
        cpu, wall = row.get("cpu_usec"), row.get("wall_s")
        return cpu / 1e6 / wall if cpu is not None and wall else None

    out += ["## CPU time of the arm's processes", "",
            "Median CPU of the run's cgroup in ms, and `(cpu / wall)` cores, the median over the rounds of "
            "each round's CPU over its wall time (a start row has no wall time, so no cores). A case that "
            "runs for a set time is read as cores against the work done.", ""]
    body = []
    for case in timed:
        row = [case]
        for key in arm_keys:
            cpu = med_field(case, key, lambda r: r.get("cpu_usec"))
            if cpu is None:
                row.append("-")
            else:
                row.append("%s (%s)" % (fmt(cpu / 1000), fmt(med_field(case, key, cores_of), 2)))
        body.append(row)
    out += table(["case"] + arm_keys, body) + [""]

    out += ["## Peak memory", "", "Median `memory.peak` of the run's cgroup, MiB.", ""]
    body = []
    for case in timed:
        body.append([case] + [fmt(med_field(case, k, lambda r: ((r.get("memory") or {}).get("peak") or 0) / 2**20 or None))
                              for k in arm_keys])
    out += table(["case"] + arm_keys, body) + [""]

    idle = [c for c in cases if info[c].get("kind") == "idle"]
    if idle:
        out += ["## Idle sandboxes", "", "Per instance; medians over the rounds.", ""]
        body = []
        for case in idle:
            for key in arm_keys:
                if not rows_by_cell.get((case, key)):
                    continue
                body.append([case, key, fmt(median(case, key)),
                             fmt(med_field(case, key, idle_cpu_us_per_s)),
                             fmt(med_field(case, key, lambda r: r.get("idle_wakeups_per_s"))),
                             fmt(med_field(case, key, lambda r: r.get("idle_threads"))),
                             fmt(med_field(case, key, lambda r: r.get("idle_guest_busy_cores"))),
                             fmt(med_field(case, key, idle_host_cores))])
        out += table(["case", "arm", "memory MiB", "CPU µs/s", "wakeups/s", "threads", "guest CPUs", "host CPUs"], body) + [""]

    out += ["## CPU and memory, sampled", "",
            "Inside the measured windows only: the run's cgroups' cores (mean/peak), the guest's busy cores, "
            "the cgroups' memory (mean/peak MiB) and QEMU's host cores; medians over the rounds.", ""]
    body = []
    for case in cases:
        for key in arm_keys:
            if not rows_by_cell.get((case, key)):
                continue

            def s(field):
                return med_field(case, key, lambda r: (r.get("samples") or {}).get(field))

            body.append([case, key, "%s / %s" % (fmt(s("cores_mean"), 2), fmt(s("cores_peak"), 2)),
                         fmt(s("guest_busy_cores_mean"), 2),
                         "%s / %s" % (fmt(s("memory_mean_mib")), fmt(s("memory_peak_mib"))),
                         fmt(med_field(case, key, lambda r: r.get("host_cores")), 2)])
    out += table(["case", "arm", "cores", "guest busy cores", "memory MiB", "host cores"], body) + [""]

    starts = [c for c in cases if info[c].get("kind") == "start"]
    if starts:
        out += ["## Start of a sandbox", "", "Medians over the rounds, ms; `minus native` is what the sandbox adds.", ""]
        body = []
        for case in starts:
            for run in runs:
                n = run.key("native")
                for key in [k for k in arm_keys if (k.partition("@")[2] or None) == run.label]:
                    m = median(case, key)
                    if m is None:
                        continue
                    mn = median(case, n)
                    body.append([case, key, fmt(m), fmt(med_field(case, key, lambda r: r.get("p90_ms"))),
                                 fmt(med_field(case, key, lambda r: r.get("min_ms"))),
                                 fmt(m - mn) if mn is not None and key != n else "-"])
        out += table(["case", "arm", "median", "p90", "min", "minus native"], body) + [""]

    out += ["## Failed runs", "", "Measured rounds that are not ok; the output is the run's out file or its error.", ""]
    if failed:
        body = [[row.get("case"), run.key(row.get("arm", "?")), row.get("round"), row.get("status"), row.get("exit"),
                 failure_detail(row)]
                for run, row in failed]
        out += table(["case", "arm", "round", "status", "exit", "output"], body)
    else:
        out.append("None.")
    print("\n".join(out))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

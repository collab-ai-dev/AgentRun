#!/usr/bin/env python3
"""The kept native and gVisor results of the performance comparison.

Native and gVisor are measured once per set of inputs (the key) and reused, so a sentry change
boots a guest for the sentry's arms alone. The store is one directory: for each kept arm and key
`<arm>-<digest>.jsonl` (one slim row per round of each case, sorted by case and round, each with
the digest of the case's table) and `<arm>-<digest>.meta.json`.

The work disk of the key is `<--work-disk as given> <N>G cache <mode>`. Save and import store a
run's rows under the digests of the run's own copy of the cases (`<report>/init/bench/cases.toml`),
so a run made before a case changed never answers the changed case; `--cases` (default: the file
beside this script) is the cases as they are now, which re-read a kept output only where a case's
digest is still the run's.

Usage:
    baseline.py key --kernel K --image I --bench GUEST_BENCH --smp N --mem-mib N --work-disk W
                    --rounds N --warmup N --sample-ms N [--append A] [--gvisor-flags F] [--gvisor-bench DIR]
    baseline.py plan --dir D --key-file F --cases TOML --arms LIST [--only REGEX]
    baseline.py take --dir D --key-file F --report R
    baseline.py save --dir D --key-file F --report R [--max-busy 20] [--only REGEX] [--cases TOML]
    baseline.py import --dir D --report R --image I [--max-busy 20] [--cases TOML]
    baseline.py list --dir D
"""

import argparse
import glob
import hashlib
import json
import os
import re
import shlex
import socket
import subprocess
import sys
import time
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from parse import client_errors, parse_more  # noqa: E402

BASELINE_ARMS = ("native", "gvisor", "gvisor_nofp")
GVISOR_ONLY = ("gvisor_flags", "gvisor_bench_sha256")
CASE_FLAGS = ("calibration", "geomean", "more", "client_timeouts")
SLIM_DROP = ("out", "user_usec", "system_usec", "idle_window")
SLIM_SAMPLES = ("cores_mean", "cores_peak", "guest_busy_cores_mean", "memory_mean_mib", "memory_peak_mib")


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()[:16]


def case_digest(case):
    return digest({k: v for k, v in case.items() if k not in CASE_FLAGS})


def store(root, key, arm):
    inputs = {k: v for k, v in key.items() if arm != "native" or k not in GVISOR_ONLY}
    return os.path.join(root, "%s-%s" % (arm, digest(inputs)))


def whole(rows, key):
    return len(rows) == key["rounds"] + key["warmup"] and all(r.get("status") == "ok" for r in rows)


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


def write_atomic(path, text):
    tmp = path + ".tmp"
    with open(tmp, "w") as handle:
        handle.write(text)
    os.replace(tmp, path)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def load_cases(path, only=None):
    with open(path, "rb") as handle:
        cases = tomllib.load(handle)["case"]
    if only:
        pattern = re.compile(only)
        cases = [c for c in cases if pattern.search(c["name"]) or pattern.search(c.get("group", ""))]
    return {c["name"]: c for c in cases}


def load_rows(path):
    rows = []
    for line in read(path).splitlines():
        try:
            rows.append(json.loads(line))
        except ValueError:
            continue
    return rows


def kept(root, key, arm):
    base = store(root, key, arm)
    rows = {}
    for row in load_rows(base + ".jsonl"):
        rows.setdefault((row.get("case"), row.get("case_digest")), []).append(row)
    meta = load_json(base + ".meta.json", {}) or {}
    return rows, meta


def host_facts():
    cpu_model = next((l.split(":", 1)[1].strip() for l in read("/proc/cpuinfo").splitlines()
                      if l.startswith("model name")), "")
    try:
        qemu = subprocess.run(["qemu-system-x86_64", "--version"], stdout=subprocess.PIPE, text=True,
                              timeout=30).stdout.splitlines()[0]
    except (OSError, subprocess.SubprocessError, IndexError):
        qemu = ""
    return {"host": socket.gethostname(), "cpu_model": cpu_model, "host_kernel": os.uname().release, "qemu": qemu}


def image_identity(image):
    manifest = read(image + ".manifest")
    if manifest:
        return manifest
    st = os.stat(image)
    return "%d %d" % (st.st_size, int(st.st_mtime))


def measures_of(bench):
    """The bench's MEASURES; a bench without the line measured what version 1 measures."""
    m = re.search(r"(?m)^MEASURES = (\d+)", read(bench))
    return int(m.group(1)) if m else 1


def bench_sha(directory):
    if not directory:
        return ""
    h = hashlib.sha256()
    for path in sorted(glob.glob(os.path.join(directory, "*_benchmark"))):
        with open(path, "rb") as handle:
            for block in iter(lambda: handle.read(1 << 20), b""):
                h.update(block)
    return h.hexdigest()


def make_key(kernel_sha, image, measures, smp, mem_mib, append, work_disk, rounds, warmup, sample_ms,
             gvisor_flags, gvisor_bench_sha256, facts):
    key = {
        "kernel_sha256": kernel_sha,
        "image": image,
        "measures": measures,
        "smp": int(smp),
        "mem_mib": int(mem_mib),
        "append": append or "",
        "work_disk": work_disk,
        "rounds": int(rounds),
        "warmup": int(warmup),
        "sample_ms": int(sample_ms),
        "gvisor_flags": gvisor_flags or "",
        "gvisor_bench_sha256": gvisor_bench_sha256 or "",
    }
    key.update(facts)
    return key


def cmd_key(a):
    key = make_key(sha256_file(a.kernel), image_identity(a.image), measures_of(a.bench), a.smp, a.mem_mib, a.append,
                   a.work_disk, a.rounds, a.warmup, a.sample_ms, a.gvisor_flags, bench_sha(a.gvisor_bench),
                   host_facts())
    print(json.dumps(key, indent=1, sort_keys=True))
    return 0


def cmd_plan(a):
    key = load_json(a.key_file)
    cases = load_cases(a.cases, a.only)
    arms = [x for x in a.arms.split(",") if x in BASELINE_ARMS]
    skip = {}
    for arm in arms:
        rows, meta = kept(a.dir, key, arm)
        names = []
        for name, case in cases.items():
            d = case_digest(case)
            failed = (meta.get("failed") or {}).get(name)
            if whole(rows.get((name, d), []), key) or (failed and failed.get("digest") == d):
                names.append(name)
        if names:
            skip[arm] = names
    print(json.dumps(skip, sort_keys=True))
    return 0


def cmd_take(a):
    key = load_json(a.key_file)
    res = os.path.join(a.report, "res")
    os.makedirs(res, exist_ok=True)
    skip = load_json(os.path.join(a.report, "init", "bench", "skip.json"), {}) or {}
    cases = load_cases(os.path.join(a.report, "init", "bench", "cases.toml")) if os.path.exists(
        os.path.join(a.report, "init", "bench", "cases.toml")) else load_cases(os.path.join(HERE, "cases.toml"))
    own_native = {r.get("case") for r in load_rows(os.path.join(res, "results.jsonl")) if r.get("arm") == "native"}
    took, failed, lines = {}, {}, []
    for arm in BASELINE_ARMS:
        names = list(skip.get(arm, []))
        if arm == "native":
            # A calibration case that the plan did not skip still needs the kept native, so that
            # native_now has its counterpart, unless native ran it in this boot.
            names += [n for n, c in cases.items() if c.get("calibration") and n not in names and n not in own_native]
        if not names:
            continue
        rows, meta = kept(a.dir, key, arm)
        for name in names:
            case = cases.get(name)
            if case is None:
                continue
            d = case_digest(case)
            these = sorted(rows.get((name, d), []), key=lambda r: r.get("round", 0))
            tag = (meta.get("cases") or {}).get(name, {})
            fail = (meta.get("failed") or {}).get(name)
            if whole(these, key):
                for row in these:
                    row = dict(row)
                    row["baseline"] = {k: tag.get(k) for k in ("saved", "run", "host_busy_pct")}
                    lines.append(json.dumps(row, sort_keys=True))
                took[arm] = took.get(arm, 0) + 1
            elif fail and fail.get("digest") == d:
                failed.setdefault(arm, []).append(name)
    with open(os.path.join(res, "baseline.jsonl"), "w") as handle:
        for line in lines:
            handle.write(line + "\n")
    with open(os.path.join(res, "baseline-failed.json"), "w") as handle:
        json.dump(failed, handle, sort_keys=True)
    print("baseline: took %s; kept failures %s" % (
        ", ".join("%s of %d cases" % kv for kv in sorted(took.items())) or "nothing",
        ", ".join("%s of %d cases" % (k, len(v)) for k, v in sorted(failed.items())) or "none"))
    return 0


def slim(row):
    """What the report prints of a round: samples and memory only where the row has them."""
    out = {k: v for k, v in row.items() if k not in SLIM_DROP}
    if out.get("host_cores") is None:
        out.pop("host_cores", None)
    out.pop("samples", None)
    out.pop("memory", None)
    samples = row.get("samples")
    if samples:
        out["samples"] = {k: float("%.9g" % samples[k]) for k in SLIM_SAMPLES if samples.get(k) is not None}
    memory = row.get("memory")
    if memory:
        out["memory"] = {"peak": memory.get("peak")}
    if isinstance(out.get("wall_s"), (int, float)):
        out["wall_s"] = round(out["wall_s"], 6)
    return out


def as_now(row, case, report):
    """A kept output read again for `more` figures the case gained, and a failure re-judged when its
    only cause was client errors that the case no longer counts. A row's `out` is the guest's path of
    the output; the run's copy lies in `<report>/res/out`."""
    out_path = os.path.join(report, "res", "out", os.path.basename(row.get("out") or ""))
    text = read(out_path) if row.get("out") else ""
    if not text:
        return row
    wanted = [m.get("name") for m in case.get("more", []) or []]
    have = row.get("more") or {}
    if any(n not in have for n in wanted):
        row["more"] = parse_more(case, text)
    if (row.get("status") == "failed" and row.get("client_errors") and row.get("exit") == 0
            and row.get("value") is not None and not row.get("server_died")):
        if not client_errors(case, text):
            row["status"] = "ok"
            row["client_errors"] = []
    return row


def busy_of(path):
    m = re.search(r"(?m)^host_busy_pct (\S+)", read(path))
    try:
        return float(m.group(1)) if m else None
    except ValueError:
        return None


def run_cases(report, only, fallback):
    """The run's own copy of the cases, filtered by --only; an older run without one takes `fallback`."""
    own = os.path.join(report, "init", "bench", "cases.toml")
    return load_cases(own if os.path.exists(own) else fallback, only)


def stamp(path):
    """The modification time of a file, local, with its offset; now when the file is missing."""
    try:
        t = os.path.getmtime(path)
    except OSError:
        t = time.time()
    return time.strftime("%Y-%m-%dT%H:%M:%S%z", time.localtime(t))


def name_values(text):
    """A file of `name value` lines as a map; the first line of a name wins."""
    out = {}
    for line in text.splitlines():
        name, _, rest = line.partition(" ")
        if name:
            out.setdefault(name, rest)
    return out


def save(root, key, report, cases_path, only, max_busy):
    start, end = busy_of(os.path.join(report, "host-start.txt")), busy_of(os.path.join(report, "host-end.txt"))
    if start is None or end is None:
        print("baseline: nothing saved, the host's busy share at start or end is unknown")
        return 0
    if start > max_busy or end > max_busy:
        print("baseline: nothing saved, the host was %.1f %% busy at start and %.1f %% at end (at most %s)" % (
            start, end, max_busy))
        return 0
    busy = max(start, end)
    cases = run_cases(report, only, cases_path)
    now = load_cases(cases_path)
    try:
        from report import host_cores, host_samples
        samples, tck = host_samples(report)
    except ImportError:
        samples, tck, host_cores = [], 100, None
    run = os.path.basename(os.path.normpath(report))
    saved = stamp(os.path.join(report, "host-end.txt"))
    own = load_rows(os.path.join(report, "res", "results.jsonl"))
    os.makedirs(root, exist_ok=True)
    summary = []
    for arm in BASELINE_ARMS:
        mine = [r for r in own if r.get("arm") == arm and r.get("case") in cases]
        if not mine:
            continue
        by_case = {}
        for row in mine:
            row = dict(row)
            current = now.get(row["case"])
            if current is not None and case_digest(current) == case_digest(cases[row["case"]]):
                row = as_now(row, current, report)
            if host_cores and (row.get("samples") or {}).get("windows"):
                row["host_cores"] = host_cores(row["samples"]["windows"], samples, tck)
            by_case.setdefault(row["case"], []).append(row)
        rows, meta = kept(root, key, arm)
        fresh, broken = {}, {}
        for name, these in by_case.items():
            d = case_digest(cases[name])
            if whole(these, key):
                fresh[name] = (d, these)
            elif len(these) == key["rounds"] + key["warmup"] and not whole(rows.get((name, d), []), key):
                broken[name] = (d, these)
        if not fresh and not broken:
            continue
        base = store(root, key, arm)
        keep_rows = [r for (name, _), rs in rows.items() if name not in fresh for r in rs]
        new_rows = []
        for name, (d, these) in fresh.items():
            for row in these:
                s = slim(row)
                s["case_digest"] = d
                new_rows.append(s)
        every = sorted(keep_rows + new_rows, key=lambda r: (r.get("case", ""), r.get("round", 0)))
        write_atomic(base + ".jsonl", "".join(json.dumps(r, sort_keys=True) + "\n" for r in every))
        meta["inputs"] = key
        meta["host"] = name_values(read(os.path.join(report, "host.txt")))
        meta["qemu_cmdline"] = read(os.path.join(report, "qemu-cmdline.txt")).strip()
        meta["host_cpus"] = read(os.path.join(report, "cpus.txt")).splitlines()[:2]
        meta.setdefault("cases", {})
        meta.setdefault("failed", {})
        for name in fresh:
            meta["cases"][name] = {"saved": saved, "run": run, "host_busy_pct": busy}
            meta["failed"].pop(name, None)
        for name, (d, these) in broken.items():
            meta["failed"][name] = {"digest": d, "saved": saved, "run": run, "host_busy_pct": busy,
                                    "statuses": [r.get("status") for r in sorted(these, key=lambda r: r.get("round", 0))]}
        if not meta["failed"]:
            del meta["failed"]
        write_atomic(base + ".meta.json", json.dumps(meta, indent=1, sort_keys=True))
        summary.append("%s %d fresh, %d failed (%s)" % (arm, len(fresh), len(broken), os.path.basename(base)))
    print("baseline: saved " + ("; ".join(summary) if summary else "nothing new"))
    return 0


def cmd_save(a):
    key = load_json(a.key_file)
    return save(a.dir, key, a.report, a.cases or os.path.join(HERE, "cases.toml"), a.only, a.max_busy)


def cmd_import(a):
    """Rebuilds the key of a finished run from its inputs.txt, host.txt and init/bench, then saves.

    The kernel is the baseline kernel where the run named one, else its kernel; the work disk is the
    run's verbatim; the sample period is the run's argument; the host's name, CPU model, kernel and
    QEMU are the run's host.txt."""
    inputs = name_values(read(os.path.join(a.report, "inputs.txt")))
    host = name_values(read(os.path.join(a.report, "host.txt")))
    args = shlex.split(read(os.path.join(a.report, "init", "bench", "args")))

    def arg(flag, default=None):
        return args[args.index(flag) + 1] if flag in args and args.index(flag) + 1 < len(args) else default

    def word_after(text, word):
        parts = text.split()
        return parts[parts.index(word) + 1] if word in parts and parts.index(word) + 1 < len(parts) else None

    append = inputs.get("append", "none")
    flags = inputs.get("gvisor_flags", "default")
    facts = {
        "host": host.get("hostname", ""),
        "cpu_model": host.get("cpu_model", ""),
        "host_kernel": host.get("host_kernel", ""),
        "qemu": host.get("qemu", ""),
    }
    key = make_key(
        inputs.get("baseline_kernel_sha256") or inputs.get("kernel_sha256", ""),
        image_identity(a.image),
        measures_of(os.path.join(a.report, "init", "bench", "guest_bench.py")),
        inputs.get("smp", 0),
        inputs.get("mem_mib", 0),
        "" if append == "none" else append,
        inputs.get("work_disk", ""),
        inputs.get("rounds", arg("--rounds", 3)),
        inputs.get("warmup", arg("--warmup", 1)),
        arg("--sample-ms", 200),
        "" if flags == "default" else flags,
        word_after(inputs.get("gvisor_bench", ""), "sha256") or "",
        facts,
    )
    write_atomic(os.path.join(a.report, "baseline-key.json"), json.dumps(key, indent=1, sort_keys=True))
    return save(a.dir, key, a.report, a.cases or os.path.join(HERE, "cases.toml"), None, a.max_busy)


def cmd_list(a):
    for path in sorted(glob.glob(os.path.join(a.dir, "*.meta.json"))):
        meta = load_json(path, {}) or {}
        inputs = meta.get("inputs") or {}
        print("%s: %d cases, %d runs, %d failures, kernel %s, rounds %s+%s, host %s" % (
            os.path.basename(path)[: -len(".meta.json")], len(meta.get("cases") or {}),
            len({(c.get("run")) for c in (meta.get("cases") or {}).values()}), len(meta.get("failed") or {}),
            str(inputs.get("kernel_sha256", ""))[:12], inputs.get("rounds"), inputs.get("warmup"), inputs.get("host")))
    return 0


def main(argv):
    p = argparse.ArgumentParser(description="the kept native and gVisor results")
    sub = p.add_subparsers(dest="command", required=True)
    k = sub.add_parser("key")
    for flag in ("--kernel", "--image", "--bench", "--smp", "--mem-mib", "--work-disk", "--rounds", "--warmup", "--sample-ms"):
        k.add_argument(flag, required=True)
    k.add_argument("--append", default="")
    k.add_argument("--gvisor-flags", default="")
    k.add_argument("--gvisor-bench", default="")
    pl = sub.add_parser("plan")
    for flag in ("--dir", "--key-file", "--cases", "--arms"):
        pl.add_argument(flag, required=True)
    pl.add_argument("--only")
    t = sub.add_parser("take")
    for flag in ("--dir", "--key-file", "--report"):
        t.add_argument(flag, required=True)
    s = sub.add_parser("save")
    for flag in ("--dir", "--key-file", "--report"):
        s.add_argument(flag, required=True)
    s.add_argument("--max-busy", type=float, default=20)
    s.add_argument("--only")
    s.add_argument("--cases")
    i = sub.add_parser("import")
    for flag in ("--dir", "--report", "--image"):
        i.add_argument(flag, required=True)
    i.add_argument("--max-busy", type=float, default=20)
    i.add_argument("--cases")
    li = sub.add_parser("list")
    li.add_argument("--dir", required=True)
    a = p.parse_args(argv[1:])
    return {"key": cmd_key, "plan": cmd_plan, "take": cmd_take, "save": cmd_save, "import": cmd_import,
            "list": cmd_list}[a.command](a)


if __name__ == "__main__":
    sys.exit(main(sys.argv))

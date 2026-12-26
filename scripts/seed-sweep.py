#!/usr/bin/env python3
"""Runs the simulator over seeds that no run took before, and writes up each one that breaks an invariant.

Usage: scripts/seed-sweep.py --sim BIN --report DIR [--workloads NAME,...] [--first SEED] [--count 1000]
                             [--chunk 25] [--jobs 2] [--budget-secs 3600] [-- FLAG...]

A fixed range of seeds finds nothing after its first pass, so the range moves: without --first it starts at
the day's number since 1970 times --count. Each workload takes its seeds in chunks, --jobs at once, until the
range or the budget ends; what the budget left out is reported as not run. The flags after `--` go to every run.

A seed that broke an invariant runs twice more. Both must answer the first report again, or the run is not
deterministic, which is reported as such. For each such seed the report directory holds
<workload>-<seed>.md: the invariant, the command that replays it and the last 200 lines of its trace, in the
form of a bug report. sweep.json holds every range that ran.

Exit status: 0 when every seed of the range held, 1 when one broke an invariant or did not repeat, 2 when a
run could not be set up, 3 when the budget ended before the range and nothing broke.
"""

import argparse
import json
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

DAY_SECS = 86_400
TRACE_LINES = 200
WORKLOADS = (
    "deadline-workload,node-workload,churn-workload,quota-dst,store-workload,scheduling,warm-workload,"
    "mobility-workload,restore-workload,cell-workload"
)


class SetupError(Exception):
    pass


def run(sim, workload, seeds, flags):
    """The reports of the seeds that broke an invariant, `seeds` being first..last."""
    command = [sim, "--workload", workload, "--seeds", f"{seeds[0]}..{seeds[1]}", "--only-failures", "--json", *flags]
    ran = subprocess.run(command, capture_output=True, text=True, check=False)
    if ran.returncode not in (0, 1):
        raise SetupError(f"{' '.join(command)}: exit {ran.returncode}: {ran.stderr.strip()[-500:]}")
    reports = [json.loads(line) for line in ran.stdout.splitlines() if line.startswith("{")]
    if (ran.returncode == 1) != bool(reports):
        raise SetupError(f"{' '.join(command)}: exit {ran.returncode} with {len(reports)} report(s)")
    return reports


def name_of(report, workload):
    return report.get("workload") or report.get("scenario") or workload


def replay(name, seed, flags):
    return " ".join(["agentrun-sim", "--workload", name, "--seed", str(seed), *flags])


def write_up(sim, name, report, flags, commit, directory):
    """Runs the seed twice more, writes its page, and answers whether it repeats."""
    seed = report["seed"]
    again = [run(sim, name, (seed, seed + 1), flags) for _ in range(2)]
    repeats = all(len(a) == 1 and a[0] == report for a in again)
    traced = subprocess.run(
        [sim, "--workload", name, "--seed", str(seed), "--trace", *flags], capture_output=True, text=True, check=False
    )
    trace = traced.stderr.splitlines()[-TRACE_LINES:]
    broken = report.get("violations") or report.get("violation") or "the report names none"
    text = f"""# bug: {name} breaks an invariant with seed {seed}

## Summary

{json.dumps(broken, indent=2)[:4000]}

## Environment

- Commit: `{commit}`
- Backend: simulated

## Steps to reproduce

```sh
{replay(name, seed, flags)}
```

{"Two more runs answered the same report." if repeats else "**Two more runs did not answer the same report: the run is not deterministic.**"}

## Logs and evidence

The last {len(trace)} lines of the trace (`--trace`):

```
{chr(10).join(trace)}
```

## Acceptance criteria

- [ ] The seed holds, and is a test beside the simulator's others.
"""
    with open(os.path.join(directory, f"{name}-{seed}.md"), "w") as out:
        out.write(text)
    return repeats


def sweep(options):
    first = options.first if options.first is not None else int(time.time() // DAY_SECS) * options.count
    last = first + options.count
    commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True, check=False).stdout.strip()
    os.makedirs(options.report, exist_ok=True)
    workloads = [w.strip() for w in options.workloads.split(",") if w.strip()]
    # One chunk of each workload in turn: a budget that ends early has seen all of them.
    chunks = [
        (workload, (at, min(at + options.chunk, last)))
        for at in range(first, last, options.chunk)
        for workload in workloads
    ]
    end = time.monotonic() + options.budget_secs

    def one(chunk):
        if time.monotonic() >= end:
            return None
        return run(options.sim, *chunk, options.flags)

    with ThreadPoolExecutor(options.jobs) as pool:
        answers = list(pool.map(one, chunks))
    ran, left, broken = {w: 0 for w in workloads}, {w: 0 for w in workloads}, []
    for (workload, (a, b)), answer in zip(chunks, answers):
        (left if answer is None else ran)[workload] += b - a
        for report in answer or []:
            name = name_of(report, workload)
            repeats = write_up(options.sim, name, report, options.flags, commit or "unknown", options.report)
            broken.append({"workload": name, "seed": report["seed"], "repeats": repeats, "replay": replay(name, report["seed"], options.flags)})
    result = {"commit": commit, "first": first, "last": last, "ran": ran, "not_run": left, "broken": broken}
    with open(os.path.join(options.report, "sweep.json"), "w") as out:
        json.dump(result, out, indent=2)
    return result


def main(argv):
    flags = []
    if "--" in argv:
        at = argv.index("--")
        argv, flags = argv[:at], argv[at + 1 :]
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--sim", required=True)
    parser.add_argument("--report", required=True)
    parser.add_argument("--workloads", default=WORKLOADS)
    parser.add_argument("--first", type=int)
    parser.add_argument("--count", type=int, default=1000)
    parser.add_argument("--chunk", type=int, default=25)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--budget-secs", type=float, default=3600)
    options = parser.parse_args(argv)
    if min(options.count, options.chunk, options.jobs) < 1:
        parser.error("--count, --chunk and --jobs are at least 1")
    options.flags = flags
    try:
        result = sweep(options)
    except (SetupError, OSError) as error:
        print(f"seed-sweep: {error}", file=sys.stderr)
        return 2
    print(f"seeds {result['first']}..{result['last']} at {result['commit'] or 'an unknown commit'}")
    for workload, ran in result["ran"].items():
        left = result["not_run"][workload]
        print(f"  {workload}: {ran} ran" + (f", {left} not run: the budget ended" if left else ""))
    for seed in result["broken"]:
        print(f"BROKEN {seed['replay']}" + ("" if seed["repeats"] else " (does not repeat)"))
    if result["broken"]:
        return 1
    return 3 if any(result["not_run"].values()) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

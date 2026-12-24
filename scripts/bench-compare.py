#!/usr/bin/env python3
"""Compares the figures of AgentRun's benches: two trees on one host in one session, or a tree with a
baseline of that host.

  bench-compare.py ab --base REV --bench "agentrun-bench-control store-calls --backend sqlite"
      Builds the bench of REV and of this checkout (or of --head REV) into two target directories,
      runs both in turns, and says for each figure whether they differ.
  bench-compare.py ab --arms "COMMAND" "COMMAND"
      The same for two programs that are built already.
  bench-compare.py baseline --output FILE REPORT...
      Writes the baseline of ten or more reports of an exclusive host.
  bench-compare.py judge --baseline FILE REPORT...
      Judges the reports of a new tree by it.

A bench is any program that prints a JSON report with `build.commit`, the tree it was built from, and
`metrics`, a map from a figure's name to its `value`, its `unit` and which way is `better`.

How two trees are told apart. A round runs each program twice, A B B A and the next one B A A B, so that
a host that gets slower or faster meets both alike. The two runs of one program in one round should be
equal: the most they ever differ by is the noise of this host, figure by figure. A figure differs only
where the ratio of the two programs is outside that noise, the same way, in four rounds of five.

Exit codes: 0 nothing is worse; 1 a figure is worse; 2 the arguments, or the two programs, were refused;
3 a program failed, or the host was not quiet for enough rounds."""

import argparse
import ctypes
import hashlib
import json
import math
import os
import resource
import shlex
import shutil
import statistics
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LEAST_ROUNDS = 5
# The share of the bench's processors that other programs may use in a round that counts.
QUIET = 0.05
LEAST_BASELINE = 10


class Refused(Exception):
    """The arguments or the programs are not fit to compare (exit 2)."""


class Failed(Exception):
    """A program or the host failed the run (exit 3)."""


# ---- the host


def cpu_list(text):
    """The processors of `0-3,8`."""
    cpus = set()
    for part in text.strip().split(","):
        first, _, last = part.partition("-")
        cpus.update(range(int(first), int(last or first) + 1))
    return cpus


def with_siblings(cpus):
    """`cpus` and the threads that share a core with them."""
    every = set(cpus)
    for cpu in cpus:
        path = f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list"
        if os.path.exists(path):
            with open(path) as handle:
                every |= cpu_list(handle.read())
    return every


def busy_seconds(cpus=None):
    """The seconds the host's processors were busy since its start, those of `cpus` alone where they are
    named; None where the host does not say."""
    tick = os.sysconf("SC_CLK_TCK")
    if os.path.exists("/proc/stat"):
        busy = 0
        with open("/proc/stat") as handle:
            for line in handle:
                name, *fields = line.split()
                whole = cpus is None and name == "cpu"
                one = cpus is not None and name[:3] == "cpu" and name[3:].isdigit() and int(name[3:]) in cpus
                if whole or one:
                    values = [int(field) for field in fields[:8]]
                    busy += sum(values) - values[3] - values[4]
        return busy / tick
    if sys.platform == "darwin" and cpus is None:
        library = ctypes.CDLL(None)
        library.mach_host_self.restype = ctypes.c_uint
        ticks, count = (ctypes.c_uint * 4)(), ctypes.c_uint(4)
        if library.host_statistics(library.mach_host_self(), 3, ticks, ctypes.byref(count)) == 0:
            user, system, _idle, nice = ticks
            return (user + system + nice) / tick
    return None


def own_seconds():
    used = resource.getrusage(resource.RUSAGE_CHILDREN)
    return used.ru_utime + used.ru_stime


class Bench:
    """The programs of a comparison, each run to its end, and what others did beside them."""

    def __init__(self, commands, cpus=None):
        self.commands = commands
        self.watched = with_siblings(cpus) if cpus else None
        self.pinned = ["taskset", "-c", ",".join(map(str, sorted(cpus)))] if cpus else []
        self.processors = len(self.watched) if self.watched else os.cpu_count()

    def __call__(self, arm):
        """Runs one arm: its report, and the share of the processors that others used meanwhile (None
        where the host does not say). A process that the bench starts and does not wait for counts as
        another's."""
        busy, own, started = busy_seconds(self.watched), own_seconds(), time.monotonic()
        command = self.pinned + self.commands[arm]
        ran = subprocess.run(command, capture_output=True, text=True, check=False)
        wall = time.monotonic() - started
        if ran.returncode != 0:
            raise Failed(f"{shlex.join(command)} ended with {ran.returncode}: {ran.stderr.strip()[-2000:]}")
        try:
            report = json.loads(ran.stdout)
        except ValueError as error:
            raise Failed(f"{shlex.join(command)} printed no report: {error}") from error
        others = None
        if busy is not None:
            others = busy_seconds(self.watched) - busy - (own_seconds() - own)
            others = max(0.0, others / (wall * self.processors))
        return report, others


# ---- the judgement


def built_from(report):
    return (report.get("build") or {}).get("commit")


def check_arms(first, second, expected=(None, None), same=False):
    """Refuses two programs that are not the two trees they should be. A target directory that two trees
    share hands one of them the program of the other."""
    for report, name in zip((first, second), expected):
        if name is not None and built_from(report) != name:
            raise Refused(f"the program of {name} says it was built from {built_from(report)}")
    if not same and built_from(first) is None and built_from(second) is None:
        raise Refused("neither program says which tree it was built from (AGENTRUN_BUILD_COMMIT)")
    if not same and built_from(first) == built_from(second):
        raise Refused(f"both programs were built from {built_from(first)}: there is nothing to compare")
    if not first.get("metrics"):
        raise Refused("the first program's report has no metrics")


def values(report):
    return {name: figure["value"] for name, figure in report["metrics"].items()}


def twice(name, rounds):
    """The two runs of one program in one round, for each program and round."""
    return [(run[0][name], run[1][name]) for pair in rounds for run in pair]


def judge(rounds, figures):
    """What each figure of `figures` came to. A round is the two runs of A and the two of B, each a map
    from name to value."""
    needed = math.ceil(len(rounds) * 4 / 5)
    judged = {}
    for name, figure in figures.items():
        if not all(name in run for pair in rounds for arm in pair for run in arm):
            judged[name] = {"verdict": "not in every run", "unit": figure["unit"]}
            continue
        a = [run[name] for first, _ in rounds for run in first]
        b = [run[name] for _, second in rounds for run in second]
        row = {"unit": figure["unit"], "a": statistics.median(a), "b": statistics.median(b)}
        judged[name] = row
        if min(a + b) <= 0:
            row["verdict"] = "no difference" if a == b else "no ratio"
            continue
        noise = max(abs(math.log(again / once)) for once, again in twice(name, rounds))
        steps = [math.log(sum(r[name] for r in second) / sum(r[name] for r in first)) for first, second in rounds]
        higher = sum(step > noise for step in steps)
        lower = sum(step < -noise for step in steps)
        row.update(noise=math.exp(noise) - 1, ratio=math.exp(statistics.median(steps)), rounds=max(higher, lower))
        if row["rounds"] < needed:
            row["verdict"] = "no difference"
        else:
            row["verdict"] = "worse" if (higher > lower) == (figure["better"] == "lower") else "better"
    return judged


def compare(run, count, shared=False, expected=(None, None), same=False, say=lambda text: None):
    """Runs the arms 0 and 1 in turns by `run` until `count` rounds count, and judges them."""
    if count < LEAST_ROUNDS:
        raise Refused(f"at least {LEAST_ROUNDS} rounds are needed, not {count}")
    # The first run of a program reads it from the disk, and says which tree it is of.
    first, second = run(0)[0], run(1)[0]
    check_arms(first, second, expected, same)
    figures = first["metrics"]
    rounds, noisy, unread = [], 0, False
    while len(rounds) < count:
        order = (0, 1, 1, 0) if (len(rounds) + noisy) % 2 == 0 else (1, 0, 0, 1)
        arms, worst = ([], []), 0.0
        for arm in order:
            report, others = run(arm)
            arms[arm].append(values(report))
            unread |= others is None
            worst = max(worst, others or 0.0)
        if worst > QUIET and not shared:
            noisy += 1
            say(f"a round is dropped: others used {worst:.0%} of the bench's processors")
            if noisy > 2 * count:
                raise Failed(
                    f"others used more than {QUIET:.0%} of the bench's processors in {noisy} rounds: "
                    "quieten the host, pin the bench (--cpus), or say that the host is --shared"
                )
            continue
        rounds.append(arms)
        say(f"round {len(rounds)} of {count}: others used {worst:.0%}")
    return {
        "a": built_from(first),
        "b": built_from(second),
        "rounds": len(rounds),
        "dropped": noisy,
        "host": "shared" if shared else "not read" if unread else "quiet",
        "figures": judge(rounds, figures),
        "runs": rounds,
        "reports": [first, second],
    }


def text(result):
    lines = [
        f"A {result['a']}",
        f"B {result['b']}",
        f"{result['rounds']} rounds, {result['dropped']} dropped, host {result['host']}",
        f"{'figure':60} {'A':>12} {'B':>12} {'B/A':>7} {'A/A noise':>10}  verdict",
    ]
    for name, row in result["figures"].items():
        if "ratio" not in row:
            shown = f"{row.get('a', math.nan):12.6g} {row.get('b', math.nan):12.6g} {'':>7} {'':>10}"
        else:
            shown = f"{row['a']:12.6g} {row['b']:12.6g} {row['ratio']:7.3f} {row['noise']:9.1%} "
        lines.append(f"{name[:60]:60} {shown}  {row['verdict']} ({row['unit']})")
    return "\n".join(lines)


# ---- the two trees


def git(*args):
    ran = subprocess.run(["git", "-C", ROOT, *args], capture_output=True, text=True, check=False)
    if ran.returncode != 0:
        raise Refused(f"git {shlex.join(args)}: {ran.stderr.strip()}")
    return ran.stdout.strip()


def here():
    """The name of this checkout: its commit, and a digest of what differs from it."""
    commit, changed = git("rev-parse", "HEAD"), git("diff", "HEAD", "--binary")
    if not changed:
        return commit
    return f"{commit}+{hashlib.sha256(changed.encode()).hexdigest()[:12]}"


def build(tree, name, target, program, features):
    """Builds `program` of the tree at `tree` into a target directory of its own."""
    command = ["cargo", "build", "--release", "--locked", "-p", "agentrun-bench", "--bin", program]
    if features:
        command += ["--features", features]
    env = {**os.environ, "CARGO_TARGET_DIR": target, "AGENTRUN_BUILD_COMMIT": name}
    print(f"building {program} of {name}", file=sys.stderr)
    if subprocess.run(command, cwd=tree, env=env, check=False).returncode != 0:
        raise Failed(f"{program} of {name} does not build")
    return os.path.join(target, "release", program)


def unpacked(commit, into):
    """The files of `commit`, in a directory of their own: a build reads no file of this checkout."""
    shutil.rmtree(into, ignore_errors=True)
    os.makedirs(into)
    archive = subprocess.Popen(["git", "-C", ROOT, "archive", commit], stdout=subprocess.PIPE)
    unpack = subprocess.run(["tar", "-x", "-C", into], stdin=archive.stdout, check=False)
    archive.stdout.close()
    if archive.wait() != 0 or unpack.returncode != 0:
        raise Failed(f"the files of {commit} could not be unpacked")
    return into


def arms_of(args):
    """The two commands, and the trees they must say they are of."""
    if args.arms:
        return [shlex.split(arm) for arm in args.arms], (None, None)
    if not args.base or not args.bench:
        raise Refused("either --base and --bench, or --arms")
    program, *rest = shlex.split(args.bench)
    base = git("rev-parse", "--verify", f"{args.base}^{{commit}}")
    head = git("rev-parse", "--verify", f"{args.head}^{{commit}}") if args.head else None
    names = (base, head or here())
    if names[0] == names[1] and not args.same:
        raise Refused(f"both trees are {base}: there is nothing to compare")
    work = os.path.abspath(args.work or os.path.join(os.environ.get("CARGO_TARGET_DIR", "target"), "bench-compare"))
    commands = []
    for arm, (name, commit) in enumerate(zip(names, (base, head))):
        tree = unpacked(commit, os.path.join(work, f"tree-{'ab'[arm]}")) if commit else ROOT
        commands.append([build(tree, name, os.path.join(work, f"target-{'ab'[arm]}"), program, args.features), *rest])
    return commands, names


def run_ab(args):
    commands, expected = arms_of(args)
    bench = Bench(commands, cpu_list(args.cpus) if args.cpus else None)
    result = compare(bench, args.rounds, args.shared, expected, args.same, lambda line: print(line, file=sys.stderr))
    print(text(result))
    if args.output:
        with open(args.output, "w") as handle:
            json.dump(result, handle, indent=1)
    return int(any(row["verdict"] == "worse" for row in result["figures"].values()))


# ---- the baseline of a host


def key(report):
    """What two reports must share to be compared: the bench with its arguments, and the host."""
    host = report["host"]
    kernel = ".".join((host.get("kernel") or "").split(".")[:2])
    return {
        "bench": report["bench"],
        "arguments": report["command"][1:],
        "cpu": host.get("cpu_model"),
        "cores": host.get("cores"),
        "kernel": kernel,
    }


def loaded(paths):
    reports = []
    for path in paths:
        with open(path) as handle:
            reports.append(json.load(handle))
    for path, report in zip(paths, reports):
        if report.get("authority") != "exclusive":
            why = "; ".join(report.get("authority_reasons") or ["it does not say why"])
            raise Refused(f"{path} counts as {report.get('authority')}, not as exclusive: {why}")
        if key(report) != key(reports[0]):
            raise Refused(f"{path} is of another bench, of other arguments or of another host")
    return reports


def make_baseline(reports):
    if len(reports) < LEAST_BASELINE:
        raise Refused(f"a baseline is made of at least {LEAST_BASELINE} reports, not {len(reports)}")
    if len({built_from(report) for report in reports}) != 1 or built_from(reports[0]) is None:
        raise Refused("the reports are not all of one tree that they name")
    figures = {}
    for name, figure in reports[0]["metrics"].items():
        of = [report["metrics"][name]["value"] for report in reports if name in report["metrics"]]
        figures[name] = {"lowest": min(of), "highest": max(of), "unit": figure["unit"], "better": figure["better"]}
    return {"key": key(reports[0]), "commit": built_from(reports[0]), "reports": len(reports), "figures": figures}


def judge_baseline(baseline, reports):
    """The figures whose median over `reports` is worse than the worst run of the baseline, or missing."""
    if baseline["key"] != key(reports[0]):
        raise Refused("the baseline is of another bench, of other arguments or of another host")
    worse = []
    for name, of in baseline["figures"].items():
        seen = [report["metrics"][name]["value"] for report in reports if name in report["metrics"]]
        if not seen:
            worse.append(f"{name}: missing")
            continue
        median = statistics.median(seen)
        lower = of["better"] == "lower"
        limit = of["highest"] if lower else of["lowest"]
        if (median > limit) if lower else (median < limit):
            worse.append(f"{name}: {median:.6g} {of['unit']}, the baseline's worst run {limit:.6g}")
    return worse


def run_baseline(args):
    baseline = make_baseline(loaded(args.reports))
    with open(args.output, "w") as handle:
        json.dump(baseline, handle, indent=1)
        handle.write("\n")
    return 0


def run_judge(args):
    with open(args.baseline) as handle:
        baseline = json.load(handle)
    worse = judge_baseline(baseline, loaded(args.reports))
    for line in worse:
        print(f"worse: {line}")
    if not worse:
        print(f"no figure of {len(baseline['figures'])} is worse than the baseline's worst run")
    return int(bool(worse))


def parser():
    parsed = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parsed.add_subparsers(dest="command", required=True)
    ab = commands.add_parser("ab", help="two trees in turns on this host")
    ab.add_argument("--base", metavar="REV", help="the tree A")
    ab.add_argument("--head", metavar="REV", help="the tree B; this checkout, changes included, without it")
    ab.add_argument("--bench", metavar="COMMAND", help="a program of the bench crate and its arguments")
    ab.add_argument("--features", help="features of the bench crate")
    ab.add_argument("--arms", nargs=2, metavar="COMMAND", help="two programs that are built already")
    ab.add_argument("--same", action="store_true", help="compare a tree with itself, to see the noise")
    ab.add_argument("--rounds", type=int, default=LEAST_ROUNDS)
    ab.add_argument("--cpus", metavar="LIST", help="pin the bench to these processors, and watch them alone")
    ab.add_argument("--shared", action="store_true", help="keep rounds in which others used the processors")
    ab.add_argument("--work", metavar="DIR", help="where the trees and their builds go")
    ab.add_argument("--output", metavar="FILE", help="every run and the judgement, as JSON")
    ab.set_defaults(run=run_ab)
    baseline = commands.add_parser("baseline", help="the baseline of an exclusive host")
    baseline.add_argument("--output", metavar="FILE", required=True)
    baseline.add_argument("reports", nargs="+")
    baseline.set_defaults(run=run_baseline)
    judged = commands.add_parser("judge", help="new reports by a baseline")
    judged.add_argument("--baseline", metavar="FILE", required=True)
    judged.add_argument("reports", nargs="+")
    judged.set_defaults(run=run_judge)
    return parsed


def main():
    args = parser().parse_args()
    try:
        return args.run(args)
    except Refused as error:
        print(f"bench-compare.py: {error}", file=sys.stderr)
        return 2
    except Failed as error:
        print(f"bench-compare.py: {error}", file=sys.stderr)
        return 3


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Tests of the seed sweep over a stand-in for the simulator: which seeds it takes, what it writes up, and
that nothing it left out reads as passed."""

import contextlib
import importlib.util
import io
import itertools
import json
import os
import stat
import subprocess
import sys
import tempfile
import time
import types
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))

# Breaks the seeds that BROKEN names. SHAKY gives each run another digest; SETUP cannot be set up.
SIM = """#!/usr/bin/env python3
import json, os, sys, time
a = sys.argv[1:]
flag = lambda n: a[a.index(n) + 1]
name = flag("--workload")
with open(os.environ["CALLS"], "a") as out:
    out.write(json.dumps(a) + "\\n")
if name == os.environ.get("SETUP"):
    print("agentrun-sim: no such workload", file=sys.stderr); sys.exit(2)
if "--trace" in a:
    for i in range(500): print(f"line {i}", file=sys.stderr)
    sys.exit(1)
first, last = map(int, flag("--seeds").split(".."))
bad = [s for s in map(int, filter(None, os.environ.get("BROKEN", "").split(","))) if first <= s < last]
for seed in bad:
    digest = str(time.time_ns()) if os.environ.get("SHAKY") else "d1"
    print(json.dumps({"workload": name, "seed": seed, "digest": digest, "violations": [{"kind": "placed-twice"}]}))
sys.exit(1 if bad else 0)
"""


class Sweep(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = directory.name
        self.sim = os.path.join(self.dir, "sim")
        with open(self.sim, "w") as out:
            out.write(SIM)
        os.chmod(self.sim, os.stat(self.sim).st_mode | stat.S_IXUSR)

    def sweep(self, *args, **env):
        report = os.path.join(self.dir, "report")
        ran = subprocess.run(
            [sys.executable, os.path.join(SCRIPTS, "seed-sweep.py"), "--sim", self.sim, "--report", report, *args],
            capture_output=True, text=True, check=False,
            env={**os.environ, "CALLS": os.path.join(self.dir, "calls"), **env},
        )
        path = os.path.join(report, "sweep.json")
        if not os.path.exists(path):
            return ran, None
        with open(path) as result:
            return ran, json.load(result)

    def calls(self):
        with open(os.path.join(self.dir, "calls")) as calls:
            return [json.loads(line) for line in calls]

    def test_every_seed_of_the_range_runs_once_for_each_workload(self):
        ran, result = self.sweep("--workloads", "a,b", "--first", "100", "--count", "10", "--chunk", "4", "--", "--sparse-checks")
        self.assertEqual(ran.returncode, 0, ran.stderr)
        taken = {"a": [], "b": []}
        for call in self.calls():
            self.assertIn("--sparse-checks", call)
            first, last = map(int, call[call.index("--seeds") + 1].split(".."))
            taken[call[call.index("--workload") + 1]] += range(first, last)
        self.assertEqual({w: sorted(s) for w, s in taken.items()}, {"a": list(range(100, 110)), "b": list(range(100, 110))})
        self.assertEqual((result["ran"], result["not_run"]), ({"a": 10, "b": 10}, {"a": 0, "b": 0}))

    def test_without_a_first_seed_the_range_is_the_day_s(self):
        _, result = self.sweep("--workloads", "a", "--count", "10")
        self.assertEqual((result["first"] % 10, result["last"] - result["first"]), (0, 10))
        self.assertGreater(result["first"], 20_000 * 10)

    def test_a_broken_seed_is_red_with_its_replay_and_its_page(self):
        ran, result = self.sweep("--workloads", "a,b", "--first", "0", "--count", "30", "--", "--nodes", "9", BROKEN="17")
        self.assertEqual(ran.returncode, 1)
        self.assertIn("BROKEN agentrun-sim --workload a --seed 17 --nodes 9\n", ran.stdout)
        self.assertEqual([(s["workload"], s["seed"], s["repeats"]) for s in result["broken"]], [("a", 17, True), ("b", 17, True)])
        with open(os.path.join(self.dir, "report", "a-17.md")) as page:
            text = page.read()
        for part in ("placed-twice", "agentrun-sim --workload a --seed 17 --nodes 9", "line 499", "line 300", "answered the same report"):
            self.assertIn(part, text)
        self.assertNotIn("line 299\n", text)

    def test_a_seed_that_does_not_repeat_says_so(self):
        ran, result = self.sweep("--workloads", "a", "--first", "0", "--count", "5", BROKEN="3", SHAKY="1")
        self.assertEqual((ran.returncode, result["broken"][0]["repeats"]), (1, False))
        self.assertIn("does not repeat", ran.stdout)

    def test_what_the_budget_left_out_is_not_run_and_not_passed(self):
        # The clock moves by one at each look: the first two chunks are inside the budget.
        spec = importlib.util.spec_from_file_location("seed_sweep", os.path.join(SCRIPTS, "seed-sweep.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        os.environ["CALLS"] = os.path.join(self.dir, "calls")
        self.addCleanup(os.environ.pop, "CALLS")
        looks = itertools.count()
        module.time = types.SimpleNamespace(time=time.time, monotonic=lambda: next(looks))
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = module.main(
                ["--sim", self.sim, "--report", os.path.join(self.dir, "report"), "--workloads", "a,b"]
                + ["--first", "0", "--count", "40", "--chunk", "10", "--jobs", "1", "--budget-secs", "3"]
            )
        self.assertEqual(code, 3)
        self.assertIn("  a: 10 ran, 30 not run: the budget ended\n  b: 10 ran, 30 not run: the budget ended\n", out.getvalue())

    def test_a_run_that_cannot_be_set_up_is_no_pass(self):
        ran, result = self.sweep("--workloads", "a,b", "--first", "0", "--count", "5", SETUP="b")
        self.assertEqual((ran.returncode, result), (2, None))
        self.assertIn("no such workload", ran.stderr)


if __name__ == "__main__":
    unittest.main()

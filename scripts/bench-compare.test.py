#!/usr/bin/env python3
"""Tests of bench-compare.py, over benches whose times are made up: what it must see, what it must not,
and what it must refuse."""

import importlib.util
import json
import os
import random
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "bench-compare.py")
spec = importlib.util.spec_from_file_location("bench_compare", SCRIPT)
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)


def report(commit, metrics, **more):
    figures = {name: {"value": value, "unit": "us", "better": "lower"} for name, value in metrics.items()}
    return {"build": {"commit": commit}, "metrics": figures, **more}


def bench(times, noise, seed, others=0.0, drift=0.0):
    """Two arms with a time each. A run is off by up to `noise` in all; the host slows by `drift` a run."""
    draw, ran = random.Random(seed), []

    def run(arm):
        ran.append(arm)
        slower = (1 + drift) ** len(ran)
        value = times[arm] * draw.uniform(1 - noise / 2, 1 + noise / 2) * slower
        return report("ab"[arm], {"time": value, "calls": 7}), others

    run.ran = ran
    return run


def verdict(run, **more):
    return tool.compare(run, 5, **more)["figures"]["time"]["verdict"]


class Turns(unittest.TestCase):
    def test_one_build_against_itself_shows_no_difference_in_twenty_of_twenty(self):
        for seed in range(20):
            self.assertEqual(verdict(bench((100, 100), 0.05, seed)), "no difference", seed)

    def test_a_tenth_more_is_seen_and_so_is_a_tenth_less(self):
        for seed in range(20):
            self.assertEqual(verdict(bench((100, 110), 0.05, seed)), "worse", seed)
            self.assertEqual(verdict(bench((110, 100), 0.05, seed)), "better", seed)

    def test_a_change_smaller_than_the_noise_is_not_claimed(self):
        for seed in range(20):
            self.assertEqual(verdict(bench((100, 102), 0.10, seed)), "no difference", seed)

    def test_a_host_that_slows_down_all_the_time_blames_neither_tree(self):
        # In turns A, B the second would be 3 % slower in every round.
        self.assertEqual(verdict(bench((100, 100), 0.001, 1, drift=0.03)), "no difference")

    def test_both_trees_are_first_equally_often(self):
        run = bench((1, 1), 0, 1)
        tool.compare(run, 6)
        self.assertEqual(run.ran[2:10], [0, 1, 1, 0, 1, 0, 0, 1])

    def test_one_round_that_agrees_by_chance_is_not_enough(self):
        rounds = [([{"t": 100}, {"t": 100}], [{"t": b}, {"t": b}]) for b in (130, 130, 130, 100, 100)]
        figures = {"t": {"unit": "us", "better": "lower"}}
        self.assertEqual(tool.judge(rounds, figures)["t"]["verdict"], "no difference")
        rounds[3] = rounds[0]
        self.assertEqual(tool.judge(rounds, figures)["t"]["verdict"], "worse")

    def test_a_rate_is_worse_when_it_falls(self):
        rounds = [([{"r": 100}, {"r": 101}], [{"r": 80}, {"r": 81}])] * 5
        self.assertEqual(tool.judge(rounds, {"r": {"unit": "1/s", "better": "higher"}})["r"]["verdict"], "worse")

    def test_a_count_that_does_not_move_has_no_noise(self):
        self.assertEqual(tool.compare(bench((1, 1), 0.05, 1), 5)["figures"]["calls"]["verdict"], "no difference")

    def test_a_figure_that_a_run_lacks_is_not_judged(self):
        rounds = [([{"t": 1}, {"t": 1}], [{"t": 1}, {}])] * 5
        judged = tool.judge(rounds, {"t": {"unit": "us", "better": "lower"}})
        self.assertEqual(judged["t"]["verdict"], "not in every run")


class Host(unittest.TestCase):
    def test_rounds_beside_another_program_do_not_count(self):
        with self.assertRaisesRegex(tool.Failed, "more than 5%"):
            tool.compare(bench((1, 1), 0, 1, others=0.2), 5)

    def test_a_shared_host_is_named_as_one(self):
        self.assertEqual(tool.compare(bench((1, 1), 0, 1, others=0.2), 5, shared=True)["host"], "shared")

    def test_the_processors_of_a_list(self):
        self.assertEqual(tool.cpu_list("0-2,8\n"), {0, 1, 2, 8})

    def test_what_another_program_uses_is_seen(self):
        if tool.busy_seconds() is None:
            self.skipTest("this host does not say how busy its processors are")
        spin = "while True: pass"
        other = subprocess.Popen([sys.executable, "-c", spin])
        try:
            _, others = tool.Bench([[sys.executable, "-c", "import time; time.sleep(1); print('{}')"]])(0)
        finally:
            other.kill()
            other.wait()
        # A whole processor, or what a busy host gave it of one.
        self.assertGreater(others, 0.3 / os.cpu_count())


class Refusals(unittest.TestCase):
    def test_the_same_tree_twice_is_refused(self):
        with self.assertRaisesRegex(tool.Refused, "nothing to compare"):
            tool.compare(lambda arm: (report("a", {"time": 1}), 0.0), 5)

    def test_too_few_rounds_are_refused(self):
        with self.assertRaisesRegex(tool.Refused, "at least 5 rounds"):
            tool.compare(bench((1, 1), 0, 1), 4)

    def test_a_program_of_another_tree_is_refused_before_the_first_round(self):
        run = bench((1, 1), 0, 1)
        with self.assertRaisesRegex(tool.Refused, "built from b"):
            tool.compare(run, 5, expected=("a", "the tree of b"))
        self.assertEqual(run.ran, [0, 1])

    def test_a_program_that_names_no_tree_is_refused(self):
        with self.assertRaisesRegex(tool.Refused, "which tree"):
            tool.compare(lambda arm: (report(None, {"time": 1}), 0.0), 5)


class Program(unittest.TestCase):
    """The script itself, over two small programs."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def arm(self, commit, value):
        path = os.path.join(self.dir.name, f"{commit}-{value}.py")
        with open(path, "w") as handle:
            handle.write(f"print({json.dumps(report(commit, {'time': value}))!r})")
        return f"{sys.executable} {path}"

    def run_script(self, *args):
        return subprocess.run([sys.executable, SCRIPT, *args], capture_output=True, text=True, check=False)

    def test_a_slower_tree_ends_with_1_and_an_equal_one_with_0(self):
        ran = self.run_script("ab", "--shared", "--arms", self.arm("a", 100), self.arm("b", 110))
        self.assertEqual(ran.returncode, 1, ran.stderr)
        self.assertIn("1.100", ran.stdout)
        ran = self.run_script("ab", "--shared", "--arms", self.arm("a", 100), self.arm("b", 100))
        self.assertEqual(ran.returncode, 0, ran.stderr)

    def test_one_program_for_both_trees_ends_with_2(self):
        ran = self.run_script("ab", "--shared", "--arms", self.arm("a", 100), self.arm("a", 100))
        self.assertEqual(ran.returncode, 2, ran.stdout)

    def test_a_program_that_fails_ends_with_3(self):
        ran = self.run_script("ab", "--shared", "--arms", self.arm("a", 100), "false")
        self.assertEqual(ran.returncode, 3, ran.stdout)


HOST = {"cpu_model": "cpu", "cores": 8, "kernel": "6.8.0-45-generic"}


class Baseline(unittest.TestCase):
    def reports(self, values, commit="a", **more):
        head = {"bench": "b", "command": ["b", "--x"], "host": HOST, "authority": "exclusive", **more}
        return [report(commit, {"time": value}, **head) for value in values]

    def test_a_median_beyond_the_worst_run_is_worse(self):
        baseline = tool.make_baseline(self.reports(range(100, 110)))
        self.assertEqual(tool.judge_baseline(baseline, self.reports([108, 109, 140])), [])
        self.assertEqual(len(tool.judge_baseline(baseline, self.reports([108, 110, 111]))), 1)

    def test_a_figure_that_is_gone_is_worse(self):
        baseline = tool.make_baseline(self.reports(range(100, 110)))
        gone = self.reports([1])
        gone[0]["metrics"] = {}
        self.assertEqual(tool.judge_baseline(baseline, gone), ["time: missing"])

    def test_nine_runs_two_trees_and_another_host_are_refused(self):
        with self.assertRaisesRegex(tool.Refused, "at least 10"):
            tool.make_baseline(self.reports(range(9)))
        with self.assertRaisesRegex(tool.Refused, "one tree"):
            tool.make_baseline(self.reports(range(9)) + self.reports([1], commit="b"))
        baseline = tool.make_baseline(self.reports(range(1, 11)))
        with self.assertRaisesRegex(tool.Refused, "another host"):
            tool.judge_baseline(baseline, self.reports([1], host={**HOST, "cores": 4}))

    def test_a_report_of_a_shared_host_is_refused(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = os.path.join(scratch, "report.json")
            with open(path, "w") as handle:
                json.dump(self.reports([1], authority="shared", authority_reasons=["the host was busy"])[0], handle)
            with self.assertRaisesRegex(tool.Refused, "the host was busy"):
                tool.loaded([path])


if __name__ == "__main__":
    unittest.main()

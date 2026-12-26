#!/usr/bin/env python3
"""Tests of drill-verdict.sh: small drills, each a script of its own over a list of its own, whose
last line and exit status are what a runner reads."""

import os
import subprocess
import tempfile
import unittest

VERDICT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "drill-verdict.sh")


class Verdict(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def path(self, name):
        return os.path.join(self.dir.name, name)

    def write(self, name, text):
        with open(self.path(name), "w") as handle:
            handle.write(text)
        return self.path(name)

    def drill(self, body, listed="", strict=False):
        """Runs a drill named `small` and answers its exit status and its lines."""
        steps = self.write("steps.tsv", "# a list\n" + listed)
        script = self.write(
            "small.sh",
            f'acc_note() {{ printf "%s\\n" "$*"; }}\nsource "{VERDICT}"\n{body}\nacc_result small\n',
        )
        env = {"PATH": os.environ["PATH"], "ACC_UNPORTED_STEPS": steps, "ACC_STRICT": str(int(strict))}
        ran = subprocess.run(["bash", script], env=env, capture_output=True, text=True, check=False)
        self.assertEqual(ran.stderr, "")
        return ran.returncode, ran.stdout.splitlines()

    LISTED = "small\ta move is seen\t0042\n"

    def test_a_listed_step_is_neither_passed_nor_failed(self):
        status, lines = self.drill('acc_pass one\nacc_unported "a move is seen" "no counter"', self.LISTED)
        self.assertEqual(lines[1], "UNPORTED a move is seen: no counter (issue 0042)")
        self.assertEqual(lines[-1], "RESULT passed: 1 passed, 0 failed, 1 unported, 0 skipped; small")
        self.assertEqual(status, 0)

    def test_a_failure_shows_beside_an_unported_step(self):
        body = 'acc_unported "a move is seen" "no counter"\nacc_fail "the guest answers: expected 1, got 2"'
        status, lines = self.drill(body, self.LISTED)
        self.assertEqual(lines[-1], "RESULT failed: 0 passed, 1 failed, 1 unported, 0 skipped; small")
        self.assertEqual(status, 1)

    def test_a_step_the_list_does_not_name_fails(self):
        status, lines = self.drill('acc_unported "another step" "no counter"', self.LISTED)
        self.assertIn("FAIL another step: cannot run and", lines[0])
        self.assertEqual(status, 1)

    def test_another_drill_s_line_is_not_this_one_s(self):
        status, _ = self.drill('acc_unported "a move is seen" why', "other\ta move is seen\t0042\n")
        self.assertEqual(status, 1)
        status, _ = self.drill('acc_unported "a move is seen" why', "any\ta move is seen\t0042\n")
        self.assertEqual(status, 0)

    def test_a_listed_step_that_passes_fails_until_its_line_is_gone(self):
        for passed in ('acc_pass "a move is seen"', 'acc_pass "a move is seen (3)" "a move is seen"'):
            status, lines = self.drill(passed, self.LISTED)
            self.assertIn("remove its line", lines[0])
            self.assertEqual(status, 1)
            status, lines = self.drill(passed)
            self.assertEqual(lines[-1], "RESULT passed: 1 passed, 0 failed, 0 unported, 0 skipped; small")
            self.assertEqual(status, 0)

    def test_the_body_of_a_step_runs_once_its_line_is_gone(self):
        body = 'if acc_ported "a move is seen"; then acc_pass "a move is seen"; else acc_unported "a move is seen" why; fi'
        self.assertIn("UNPORTED a move is seen: why (issue 0042)", self.drill(body, self.LISTED)[1])
        self.assertIn("PASS a move is seen", self.drill(body)[1])

    def test_a_star_stands_for_what_the_drill_fills_in_and_nothing_else_is_special(self):
        listed = "small\t*: 1 (a) of [ab]? steps\t0042\n"
        self.assertEqual(self.drill('acc_unported "node_b: 1 (a) of [ab]? steps" why', listed)[0], 0)
        self.assertEqual(self.drill('acc_unported "node_b: 1 (a) of ax steps" why', listed)[0], 1)

    def test_a_strict_run_does_not_pass_with_an_unported_step(self):
        body = 'acc_pass one\nacc_unported "a move is seen" why'
        status, lines = self.drill(body, self.LISTED, strict=True)
        self.assertEqual(lines[-1], "RESULT failed: 1 passed, 0 failed, 1 unported, 0 skipped; small")
        self.assertEqual(status, 1)
        self.assertEqual(self.drill("acc_pass one", strict=True)[0], 0)

    def test_a_sub_drill_s_lines_keep_their_verdict(self):
        body = "\n".join(
            f'acc_relay warm "{line}" || echo "not a verdict: {line}"'
            for line in ("PASS a", "UNPORTED b: why (issue 0042)", "SKIP c", "LATENCY d 3 ms")
        )
        status, lines = self.drill(body)
        self.assertEqual(lines[1], "UNPORTED warm: b: why (issue 0042)")
        self.assertEqual(lines[3], "not a verdict: LATENCY d 3 ms")
        self.assertEqual(lines[-1], "RESULT passed: 1 passed, 0 failed, 1 unported, 1 skipped; small")
        self.assertEqual(status, 0)
        self.assertEqual(self.drill('acc_relay warm "FAIL a"')[0], 1)

    def item(self, log, status=0):
        """What the runner makes of a drill's log and exit status."""
        path = self.write("item.log", log)
        script = f'acc_note() {{ :; }}; source "{VERDICT}"; acc_read_result "$1"; acc_item_status "$2"; echo "${{ACC_RESULT_FAILED}}|${{ACC_RESULT_UNPORTED}}|${{ACC_RESULT_SKIPPED}}"'
        ran = subprocess.run(["bash", "-c", script, "small", path, str(status)], capture_output=True, text=True, check=True)
        return ran.stdout.split()

    def test_a_runner_reads_the_counts_of_the_last_result(self):
        head = "12:00:00 UNPORTED a: why (issue 0042)\n12:00:01 RESULT "
        self.assertEqual(self.item(head + "passed: 9 passed, 0 failed, 1 unported, 2 skipped; small\n"), ["PARTIAL", "0|1|2"])
        # A failure is a failure however many steps are unported.
        self.assertEqual(self.item(head + "failed: 8 passed, 1 failed, 1 unported, 2 skipped; small\n", 1), ["FAIL", "1|1|2"])
        self.assertEqual(self.item(head + "passed: 9 passed, 0 failed, 0 unported, 0 skipped; small\n"), ["PASS", "0|0|0"])
        # A run of another kind has no counts; one that ended without its line failed.
        self.assertEqual(self.item("RESULT ci passed: 9 gate(s)\n"), ["PASS", "||"])
        self.assertEqual(self.item("12:00:00 PASS a\n", 1), ["FAIL", "||"])

    def test_a_regression_is_a_step_that_its_base_did_not_fail(self):
        base = self.write("base.log", "1:00 FAIL the quota: expected 1, got 7\n1:00 PASS a kill\n")
        now = self.write("now.log", "2:00 FAIL the quota: expected 1, got 9\n2:00 FAIL a kill: expected 200, got 404\n")
        script = f'acc_note() {{ :; }}; source "{VERDICT}"; acc_new_failures "$1" "$2"'
        ran = subprocess.run(["bash", "-c", script, "small", now, base], capture_output=True, text=True, check=True)
        self.assertEqual(ran.stdout, "a kill\n")


if __name__ == "__main__":
    unittest.main()

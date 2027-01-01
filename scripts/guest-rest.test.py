#!/usr/bin/env python3
"""The rule of scripts/guest-rest.py over readings of a guest: at rest at once, late, after a pause
that is none, and never; and a VMM that ends."""

import importlib.util
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("guest_rest", os.path.join(HERE, "guest-rest.py"))
rest = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rest)


class Guest:
    """A VMM that uses the CPUs of `usage`, one entry for each ten seconds; it ends after them."""

    def __init__(self, usage):
        self.usage, self.now = usage, 0.0

    def clock(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds

    def used(self):
        slots = round(self.now / 10)
        return sum(self.usage[:slots]) * 10 if slots <= len(self.usage) else None

    def judge(self):
        rule = rest.Rest()
        said = rest.wait(rule, 10, self.used, self.clock, self.sleep)
        return said, self.now, rule


class TheRule(unittest.TestCase):
    def test_a_guest_at_rest_is_asked_for_one_quiet_minute(self):
        said, after, rule = Guest([0.03] * 20).judge()
        self.assertEqual((said, after), (True, 60))
        self.assertEqual(len(rule.readings), 6)
        self.assertEqual(rule.readings[0], {"at_s": 10.0, "cpus": 0.03})

    def test_a_guest_that_works_first_rests_a_minute_after_its_work(self):
        said, after, _ = Guest([2.0] * 40 + [0.02] * 10).judge()
        self.assertEqual((said, after), (True, 460))

    def test_a_pause_between_two_processes_is_no_rest(self):
        said, after, _ = Guest([1.5] * 5 + [0.01] * 5 + [1.0] * 5 + [0.01] * 9).judge()
        self.assertEqual((said, after), (True, 210))

    def test_a_guest_that_never_rests_reaches_the_limit(self):
        said, after, rule = Guest([0.2] * 300).judge()
        self.assertEqual((said, after), (False, 2400))
        self.assertEqual(len(rule.readings), 240)

    def test_a_vmm_that_ends_is_no_guest_at_rest(self):
        said, _, rule = Guest([0.01] * 3).judge()
        self.assertIsNone(said)
        self.assertEqual(len(rule.readings), 3)


if __name__ == "__main__":
    unittest.main()

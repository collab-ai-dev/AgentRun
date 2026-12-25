#!/usr/bin/env python3
"""Tests of what the run of a candidate release says: a suite that did not run is never a pass."""

import importlib.util
import os
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("candidate", os.path.join(SCRIPTS, "e2b-candidate.py"))
candidate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(candidate)


def line(passed, ran, release):
    return f"e2b conformance: {passed} of {ran} cases passed (31 skipped; e2b=={release})\n"


class Verdict(unittest.TestCase):
    def test_a_release_whose_cases_all_passed(self):
        self.assertEqual(candidate.verdict(line(55, 55, "2.38.0"), "2.38.0"), (0, "e2b==2.38.0: 55 of 55 cases passed"))

    def test_the_newest_is_named_as_what_it_is(self):
        self.assertEqual(candidate.verdict(line(6, 55, "2.68.1"), "newest"), (1, "e2b==2.68.1: 6 of 55 cases passed"))

    def test_a_release_of_the_javascript_sdk(self):
        said = "e2b js conformance: 55 of 55 cases passed (11 skipped; e2b@2.55.0)\n"
        self.assertEqual(candidate.verdict(said, "js@2.55.0"), (0, "js@2.55.0: 55 of 55 cases passed"))
        self.assertEqual(candidate.verdict(said, "js@newest"), (0, "js@2.55.0: 55 of 55 cases passed"))
        # The other SDK's count is never taken for it.
        self.assertEqual(candidate.verdict(line(55, 55, "2.55.0"), "js@2.55.0")[0], 2)
        self.assertEqual(candidate.verdict(said, "2.55.0")[0], 2)

    def test_a_run_that_says_nothing_of_the_release(self):
        for output in ["", "ModuleNotFoundError: no module", line(0, 0, "2.38.0"), line(55, 55, "2.26.0")]:
            self.assertEqual(candidate.verdict(output, "2.38.0")[0], 2, output)


if __name__ == "__main__":
    unittest.main()

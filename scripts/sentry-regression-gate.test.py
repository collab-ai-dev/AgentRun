#!/usr/bin/env python3
"""The gate's own tests: its verdicts on run directories laid out as the runners leave them.

Usage:
    python3 scripts/sentry-regression-gate.test.py [-v]

Each test builds a passing regression in a temporary directory (an inputs file with made-up
digests, and a run directory for every part with run.log, exit-status, digests and res/), changes
one file, and holds the gate's verdict. The suites' own comparisons run on those results: the real
sentry-census/w/*.sh and compare.py, sentry-syscall-tests/compare.py and sentry-runtime-tests/gate.py
beside this file. The host check runs these tests before a regression. Needs grep on PATH.

Standard library only.
"""

import contextlib
import importlib.util
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
HERE = os.path.dirname(os.path.abspath(__file__))
_SPEC = importlib.util.spec_from_file_location("sentry_regression_gate", os.path.join(HERE, "sentry-regression-gate.py"))
gate = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(gate)

# The scripts that boot a guest, and so hold the gate's expression of a kernel fault.
SHELL_COPIES = ("sentry-census/run.sh", "sentry-syscall-tests/run.sh", "sentry-runtime-tests/run.sh",
                "sentry-test-host.sh")

KERNEL, SENTRY, GVSENTRY, LOSENTRY, FUZZER = "a" * 64, "b" * 64, "c" * 64, "d" * 64, "e" * 64
REFSENTRY, REFGVSENTRY, DRILLS = "f" * 64, "1" * 64, "4" * 64
SENTRY_MD5, OTHER_MD5 = "2" * 32, "3" * 32


def workloads():
    """{name: header} of the real census workloads beside the gate."""
    return gate.workloads()


class Regression:
    """A passing regression under ROOT, one directory a part, as the runners leave them."""

    def __init__(self, root):
        self.root = root
        self.inputs = self.path("inputs.txt")
        self.write("inputs.txt", "".join([
            "commit 0123456789\n",
            f"kernel /k/bzImage {KERNEL}\n",
            f"binary sentry /b/agentrun-sentry {SENTRY} {SENTRY_MD5}\n",
            f"binary gvisor-sentry /b/agentrun-sentry-gv {GVSENTRY} {OTHER_MD5}\n",
            f"binary lock-order-sentry /b/agentrun-sentry-lo {LOSENTRY} {OTHER_MD5}\n",
            f"binary fuzzer /b/agentrun-sentry-fuzz {FUZZER} {OTHER_MD5}\n",
            f"binary reference-sentry /r/agentrun-sentry {REFSENTRY} {OTHER_MD5}\n",
            f"binary reference-gvisor-sentry /r/agentrun-sentry-gv {REFGVSENTRY} {OTHER_MD5}\n",
            f"binary agent-drills /b/agent-drills {DRILLS} {OTHER_MD5}\n",
            "census /i/census.ext4\n",
            "reference none\n",
        ]))
        case = "a_test\tSuite.Case\t0\t0.10\n"
        self.run_dir("gvisor", {"kernel": KERNEL, "sentry": GVSENTRY}, {"sentry.tsv": case}, {"binaries": ""})
        self.run_dir("gv-native", {"kernel": KERNEL, "sentry": GVSENTRY}, {"native.tsv": case}, {"binaries": ""})
        every = workloads()
        self.census_dir("census", every, "fuzz: seed 1797005305")
        self.census_dir("census-fuzz", {"fuzz": every.get("fuzz", "# census: user=root modes=sentry")},
                        "fuzz: the default seed")
        mine = {n: h for n, h in every.items() if "user=root" not in h.split()}
        self.census_dir("census-one-user", mine, None, one_user=True)
        for rt in gate.RUNTIMES:
            line = f"{rt}\ttest_gate_fixture\t0\t1.00\n"
            self.run_dir(f"rt-{rt}", {"kernel": KERNEL, "sentry": SENTRY}, {"sentry.tsv": line}, {"tests": ""})
            self.run_dir(f"native-{rt}", {"kernel": KERNEL, "sentry": SENTRY}, {"native.tsv": line}, {"tests": ""})
        self.run_dir("lock-order", {"kernel": KERNEL, "sentry": LOSENTRY},
                     {"lock-order.log": "edge\tfs::Table\tfs::Node\tcrates/sentry/a.rs:1:2\tcrates/sentry/b.rs:3:4\n",
                      "sentry.tsv": case}, {"binaries": ""})
        self.run_dir("agent-drills", {"kernel": KERNEL, "sentry": SENTRY, "oci": DRILLS},
                     {"results.tsv": "agent-drill\tnative\t1\t0\t10.000\tstatus\t-\n",
                      "meta": f"sentry_md5 {SENTRY_MD5}\nworkloads agent-drill\n",
                      "out/agent-drill.native.1.out": self.drills(("one", True), ("two", True))})

    def path(self, *parts):
        return os.path.join(self.root, *parts)

    def write(self, name, text):
        path = self.path(name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)
        return path

    def read(self, name):
        with open(self.path(name)) as f:
            return f.read()

    def run_dir(self, name, digests, res, init=None):
        self.write(f"{name}/run.log", "guest-ready\nGUEST_DONE\n")
        self.write(f"{name}/exit-status", "0\n")
        self.write(f"{name}/digests", "".join(f"{k} {v}\n" for k, v in digests.items()))
        for file, text in res.items():
            self.write(f"{name}/res/{file}", text)
        for file, text in (init or {}).items():
            self.write(f"{name}/init/{file}", text)

    @staticmethod
    def drills(*drills):
        out = []
        for name, passes in drills:
            out += [f"=== sentry::tests::{name}", "drill: started the sentry"]
            out += ["DRILL PASSES", "status 0"] if passes else ["status 101"]
        return "\n".join(out) + "\nsentries left: 0\n"

    @staticmethod
    def results(names, rounds=1, status=lambda name, mode, n: 0):
        rows = []
        for n in range(1, rounds + 1):
            for name, head in names.items():
                for mode in gate.modes(head):
                    rows.append(f"{name}\t{mode}\t{n}\t{status(name, mode, n)}\t1\tstatus\t-\n")
        return "".join(rows)

    def census_dir(self, name, names, first, one_user=False):
        res = {
            "results.tsv": self.results(names),
            "meta": (f"kernel /k/bzImage\nsentry_md5 {SENTRY_MD5}\nworkloads {' '.join(names)}\n"
                     f"modes native,sentry\nrounds 1\nfuzz_seconds 600\none_user {'yes' if one_user else 'no'}\n"),
        }
        if first is not None:
            res["out/fuzz.sentry.1.out"] = f"{first}\nfuzz: child 1\nfuzz: finished=10 timed_out=0 asleep=0 calls=99 ok=9\n"
        if one_user:
            for w, head in names.items():
                if "sentry" in gate.modes(head):
                    res[f"out/{w}.sentry.1.identity"] = "Uid:\t1000\t1000\t1000\t1000\nok\n"
        self.run_dir(name, {"kernel": KERNEL, "sentry": SENTRY, "fuzzer": FUZZER}, res)

    def soak(self, listed, rounds, status=lambda name, mode, n: 0, digest=SENTRY):
        every = workloads()
        names = {n: every.get(n, "") for n in listed}
        self.run_dir("census-soak", {"kernel": KERNEL, "sentry": digest}, {
            "results.tsv": self.results(names, rounds, status),
            "meta": f"sentry_md5 {SENTRY_MD5}\nworkloads {' '.join(listed)}\nrounds {rounds}\n",
        })

    def args(self, **change):
        args = {
            "--inputs": [self.inputs],
            "--gvisor": [self.path("gvisor")],
            "--gvisor-baseline": [self.path("gv-native", "res", "native.tsv")],
            "--census": [self.path("census")],
            "--census-fuzz": [self.path("census-fuzz")],
            "--census-one-user": [self.path("census-one-user")],
            "--runtime": [f"{rt}={self.path(f'rt-{rt}')},{self.path(f'native-{rt}', 'res', 'native.tsv')}"
                          for rt in gate.RUNTIMES],
            "--lock-order": [self.path("lock-order")],
            "--agent-drills": [self.path("agent-drills")],
        }
        args.update(change)
        return [w for k, vs in args.items() if vs is not None for v in vs for w in (k, v)]


class GateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="sentry-gate-test.")
        self.r = Regression(self.tmp)

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def gate(self, args=None):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = gate.main(self.r.args() if args is None else args)
        return code, out.getvalue()

    def assertPasses(self, args=None):
        code, out = self.gate(args)
        self.assertEqual(code, 0, out)
        self.assertTrue(out.endswith("SENTRY REGRESSION PASSES\n"), out)
        return out

    def assertFails(self, part, why, args=None):
        code, out = self.gate(args)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, re.compile(rf"^FAIL\s+{re.escape(part)}(\s|$)", re.M))
        self.assertIn(why, out)
        self.assertTrue(out.endswith("SENTRY REGRESSION FAILS\n"), out)
        return out

    def reference(self, name, digest, text):
        self.r.run_dir(name, {"kernel": KERNEL, "sentry": digest}, {"sentry.tsv": text})
        return self.r.path(name, "res", "sentry.tsv")

    def python(self, reference=None):
        rt = "python3.12.3"
        tail = f",{reference}" if reference else ""
        runtimes = [f"{t}={self.r.path(f'rt-{t}')},{self.r.path(f'native-{t}', 'res', 'native.tsv')}"
                    + (tail if t == rt else "") for t in gate.RUNTIMES]
        return self.r.args(**{"--runtime": runtimes})

    def test_a_whole_regression_on_one_build_passes(self):
        out = self.assertPasses()
        self.assertNotIn("FAIL", out)

    def test_a_failed_agent_drill_fails_its_part(self):
        self.r.write("agent-drills/res/out/agent-drill.native.1.out", self.r.drills(("one", True), ("two", False)))
        self.r.write("agent-drills/res/results.tsv", "agent-drill\tnative\t1\t1\t10.000\tstatus\t-\n")
        out = self.assertFails("agent-drills", "1 of 2 drills pass")
        self.assertIn("      status 101\n", out)

    def test_the_agent_drills_count_the_lines_that_start_a_drill(self):
        text = self.r.drills(("one", True), ("two", True))
        self.r.write("agent-drills/res/out/agent-drill.native.1.out", "======== drill: the sentry's log\n" + text)
        out = self.assertPasses()
        self.assertIn("pass  agent-drills           2 of 2 drills pass\n", out)
        self.r.write("agent-drills/res/out/agent-drill.native.1.out", "=== sentry::tests::three\nstatus 101\n" + text)
        self.assertFails("agent-drills", "2 of 3 drills pass")

    def test_the_agent_drills_hold_their_own_binary(self):
        self.r.write("agent-drills/digests", f"kernel {KERNEL}\nsentry {SENTRY}\noci {REFSENTRY}\n")
        self.assertFails("agent-drills", "is not the agent-drills of the inputs")

    def test_a_native_baseline_that_fails_what_the_sentry_passes_fails_its_part(self):
        cases = [f"a_test\tSuite.Case{i}" for i in range(100)]
        self.r.write("gvisor/res/sentry.tsv", "".join(f"{c}\t0\t0.10\n" for c in cases))
        self.r.write("gv-native/res/native.tsv", "".join(f"{c}\t{1 if i < 30 else 0}\t0.10\n" for i, c in enumerate(cases)))
        self.assertFails("gvisor", "the native run fails 30 of 100 cases that pass in the sentry")
        self.r.write("gv-native/res/native.tsv", "".join(f"{c}\t{1 if i < 3 else 0}\t0.10\n" for i, c in enumerate(cases)))
        self.assertPasses()

    def test_a_test_that_skips_in_the_sentry_alone_is_a_regression(self):
        self.r.write("rt-python3.12.3/res/sentry.tsv", "python3.12.3\ttest_gate_fixture\t0\t1.00\tskip\n")
        self.assertFails("runtime python3.12.3", "regression: python3.12.3\ttest_gate_fixture (skips)")

    def test_a_skip_that_the_reference_skips_too_passes(self):
        line = "python3.12.3\ttest_gate_fixture\t0\t1.00\tskip\n"
        self.r.write("rt-python3.12.3/res/sentry.tsv", line)
        out = self.assertPasses(self.python(self.reference("ref-python", REFSENTRY, line)))
        self.assertIn("fails in the reference too: python3.12.3\ttest_gate_fixture (skips)", out)

    def test_a_skip_that_the_reference_runs_is_a_regression(self):
        self.r.write("rt-python3.12.3/res/sentry.tsv", "python3.12.3\ttest_gate_fixture\t0\t1.00\tskip\n")
        ref = self.reference("ref-python", REFSENTRY, "python3.12.3\ttest_gate_fixture\t0\t1.00\n")
        self.assertFails("runtime python3.12.3", "regression: python3.12.3\ttest_gate_fixture (skips)", self.python(ref))

    def test_a_failed_case_is_a_regression_unless_the_reference_fails_it(self):
        self.r.write("gvisor/res/sentry.tsv", "a_test\tSuite.Case\t1\t0.10\n")
        self.assertFails("gvisor", "regression: a_test\tSuite.Case (status 1)")
        ref = self.reference("ref-gvisor", REFGVSENTRY, "a_test\tSuite.Case\t1\t0.10\n")
        out = self.assertPasses(self.r.args(**{"--gvisor-reference": [ref]}))
        self.assertIn("fails in the reference too: a_test\tSuite.Case (status 1)", out)

    def test_a_reference_of_another_build_fails(self):
        ref = self.reference("ref-gvisor", SENTRY, "a_test\tSuite.Case\t1\t0.10\n")
        self.assertFails("gvisor", "is not the reference-gvisor-sentry", self.r.args(**{"--gvisor-reference": [ref]}))

    def test_a_run_that_did_not_end_with_0_fails(self):
        self.r.write("gvisor/exit-status", "4\n")
        self.assertFails("gvisor", "exited with 4: the guest did not finish")
        self.r.write("gvisor/exit-status", "143\n")
        self.assertFails("gvisor", "exited with 143: signal 15")
        os.unlink(self.r.path("gvisor", "exit-status"))
        self.assertFails("gvisor", "no exit-status")

    def test_a_native_run_that_did_not_end_fails(self):
        self.r.write("gv-native/exit-status", "4\n")
        self.assertFails("gvisor", "the native run")

    def test_a_native_results_file_made_elsewhere_counts(self):
        self.r.write("gv-native/exit-status", "4\n")
        elsewhere = self.r.write("elsewhere/native-baseline.tsv", self.r.read("gv-native/res/native.tsv"))
        self.assertPasses(self.r.args(**{"--gvisor-baseline": [elsewhere]}))

    def test_a_suite_gate_that_breaks_fails_its_part(self):
        self.r.write("native-python3.12.3/res/native.tsv", "python3.12.3\ttest_gate_fixture\tnot-a-status\t1.00\n")
        self.assertFails("runtime python3.12.3", "its gate exited with 1 and named 0 regressions")

    def test_a_part_of_another_build_fails(self):
        self.r.write("gvisor/digests", f"kernel {KERNEL}\nsentry {SENTRY}\n")
        self.assertFails("gvisor", "is not the gvisor-sentry of the inputs")
        self.r.write("gvisor/digests", f"kernel {KERNEL}\nsentry {GVSENTRY}\n")
        self.r.write("lock-order/digests", f"kernel {'0' * 64}\nsentry {LOSENTRY}\n")
        self.assertFails("lock-order", "its kernel")
        self.r.write("lock-order/digests", f"kernel {KERNEL}\nsentry {LOSENTRY}\n")
        os.unlink(self.r.path("census", "digests"))
        self.assertFails("census", "no digests")

    def test_the_census_holds_its_md5_and_its_fuzzer(self):
        meta = self.r.read("census/res/meta")
        self.r.write("census/res/meta", meta.replace(SENTRY_MD5, OTHER_MD5))
        self.assertFails("census", "res/meta names sentry_md5")
        self.r.write("census/res/meta", meta)
        self.r.write("census-fuzz/digests", f"kernel {KERNEL}\nsentry {SENTRY}\n")
        self.assertFails("census-fuzz", "no digest of its fuzzer")

    def test_a_fuzz_shorter_than_600_seconds_or_with_another_seed_fails(self):
        for part in ("census", "census-fuzz"):
            meta = self.r.read(f"{part}/res/meta")
            self.r.write(f"{part}/res/meta", meta.replace("fuzz_seconds 600", "fuzz_seconds 120"))
            self.assertFails(part, "the fuzz had 120 seconds, not 600")
            self.r.write(f"{part}/res/meta", meta.replace("fuzz_seconds 600\n", ""))
            self.assertFails(part, "the fuzz had no recorded seconds, not 600")
            self.r.write(f"{part}/res/meta", meta)
        out = self.r.read("census/res/out/fuzz.sentry.1.out")
        self.r.write("census/res/out/fuzz.sentry.1.out", out.replace("fuzz: seed 1797005305", "fuzz: the default seed"))
        self.assertFails("census", "the fuzz's first line is 'fuzz: the default seed'")
        self.r.write("census/res/out/fuzz.sentry.1.out", out)
        fuzz = self.r.read("census-fuzz/res/out/fuzz.sentry.1.out")
        self.r.write("census-fuzz/res/out/fuzz.sentry.1.out", fuzz.replace("fuzz: the default seed", "fuzz: seed 7"))
        self.assertFails("census-fuzz", "the fuzz's first line is 'fuzz: seed 7'")

    def test_a_census_whose_results_lack_a_workload_that_it_names_fails(self):
        table = self.r.read("census/res/results.tsv")
        self.r.write("census/res/results.tsv", "".join(
            line for line in table.splitlines(keepends=True) if not line.startswith("shell\t")))
        self.assertFails("census", "no result of shell")
        self.r.write("census/res/results.tsv", table)
        meta = self.r.read("census-fuzz/res/meta")
        self.r.write("census-fuzz/res/meta", meta.replace("workloads fuzz\n", "workloads fuzz shell\n"))
        self.assertFails("census-fuzz", "more than the fuzz: shell")

    def test_a_run_limited_to_some_cases_fails(self):
        self.assertEqual(self.r.read("gvisor/init/binaries"), "")
        self.assertEqual(self.r.read("rt-go1.22/init/tests"), "")
        self.assertPasses()
        self.r.write("gvisor/init/binaries", "socket_.*")
        self.assertFails("gvisor", "the run was limited to the binaries that match 'socket_.*'")
        self.r.write("gvisor/init/binaries", "")
        self.r.write("rt-go1.22/init/tests", "^runtime$")
        self.assertFails("runtime go1.22", "the run was limited to the tests that match '^runtime$'")

    def test_the_census_of_one_user_holds_its_mode_its_workloads_and_the_sentrys_identity(self):
        part, w = "census-one-user", "shell"
        meta = self.r.read(f"{part}/res/meta")
        self.r.write(f"{part}/res/meta", meta.replace("one_user yes", "one_user no"))
        self.assertFails(part, "one_user")
        self.r.write(f"{part}/res/meta", meta)
        table = self.r.read(f"{part}/res/results.tsv")
        self.r.write(f"{part}/res/results.tsv", table.replace(f"{w}\tsentry\t1\t0\t", f"{w}\tnative\t9\t0\t"))
        self.assertFails(part, f"missing {w}")
        self.r.write(f"{part}/res/results.tsv", table.replace(f"{w}\tsentry\t1\t0\t", f"{w}\tsentry\t1\t97\t"))
        self.assertFails(part, f"regression: census\t{w}")
        self.r.write(f"{part}/res/results.tsv", table)
        for path in os.listdir(self.r.path(part, "res", "out")):
            if path.endswith(".identity"):
                os.unlink(self.r.path(part, "res", "out", path))
        self.assertFails(part, "no run checked the sentry's identity")

    def test_inputs_without_whole_digests_fail(self):
        text = self.r.read("inputs.txt")
        self.r.write("inputs.txt", text.replace(KERNEL, KERNEL[:16]).replace(SENTRY, SENTRY[:16]))
        out = self.assertFails("inputs", "names no kernel, sentry")
        self.assertIn("the inputs name no", out)

    def test_the_inputs_are_required(self):
        args = self.r.args(**{"--inputs": None})
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
            gate.main(args)
        self.assertEqual(raised.exception.code, 2)

    def test_a_guest_that_a_signal_stopped_names_the_signal_and_its_sender(self):
        self.r.write("gvisor/exit-status", "143\n")
        self.r.write("gvisor/run.log", "guest-ready\nqemu-system-x86_64: terminating on signal 15 from pid 4321\n")
        self.assertFails("gvisor", "exited with 143: signal 15; signal 15 from process 4321 ended its QEMU: "
                                   "the guest was stopped from outside")
        self.r.write("gvisor/exit-status", "124\n")
        self.r.write("gvisor/run.log", "guest-ready\nprogress 500 failed 3\n")
        out = self.assertFails("gvisor", "its run.sh exited with 124")
        self.assertNotIn("ended its QEMU", out)

    def test_a_soak_passes_when_each_round_of_each_workload_passes(self):
        self.r.soak(["io-probe", "exec-probe"], 5)
        out = self.assertPasses(self.r.args(**{"--census-soak": [self.r.path("census-soak")]}))
        self.assertIn("pass  census-soak            2 workloads, 5 rounds each: io-probe exec-probe\n", out)

    def test_a_soak_fails_on_a_workload_that_fails_one_round(self):
        self.r.soak(["io-probe", "exec-probe"], 5,
                    status=lambda name, mode, n: 1 if (name, mode, n) == ("io-probe", "sentry", 3) else 0)
        out = self.assertFails("census-soak", "regression: census-soak\tio-probe (flaky)",
                               self.r.args(**{"--census-soak": [self.r.path("census-soak")]}))
        self.assertNotIn("regression: census-soak\texec-probe", out)

    def test_a_soak_fails_with_a_round_that_did_not_run_and_with_one_round(self):
        soak = self.r.args(**{"--census-soak": [self.r.path("census-soak")]})
        self.r.soak(["io-probe", "exec-probe"], 5)
        table = self.r.read("census-soak/res/results.tsv")
        self.r.write("census-soak/res/results.tsv", table.replace("io-probe\tsentry\t5\t0\t1\tstatus\t-\n", ""))
        self.assertFails("census-soak", "fewer rounds of io-probe", soak)
        self.r.soak(["io-probe"], 1)
        self.assertFails("census-soak", "names 1 workloads and 1 rounds: no soak", soak)

    def test_a_soak_holds_its_build(self):
        self.r.soak(["io-probe", "exec-probe"], 5, digest=REFSENTRY)
        self.assertFails("census-soak", "is not the sentry of the inputs",
                         self.r.args(**{"--census-soak": [self.r.path("census-soak")]}))

    def test_the_census_names_a_flaky_workload_and_one_with_no_answer(self):
        table = self.r.read("census/res/results.tsv")
        rows = [line for line in table.splitlines(keepends=True) if not line.startswith(("node\t", "curl\t"))]

        def census(node_sentry, curl):
            out = list(rows)
            for n, s in ((1, node_sentry[0]), (2, node_sentry[1])):
                out.append(f"node\tnative\t{n}\t0\t1\tstatus\t-\n")
                out.append(f"node\tsentry\t{n}\t{s}\t1\tstatus\t-\n")
            for n in (1, 2):
                for mode in ("native", "sentry"):
                    out.append(f"curl\t{mode}\t{n}\t{curl}\t1\tstatus\t-\n")
            self.r.write("census/res/results.tsv", "".join(out))

        census((124, 0), 7)
        out = self.assertPasses()
        self.assertIn("      flaky: node (n1:0 1s s1:124 1s n2:0 1s s2:0 1s)\n", out)
        self.assertIn("      no answer: curl (n1:7 1s s1:7 1s n2:7 1s s2:7 1s)\n", out)
        census((124, 124), 7)
        self.assertFails("census", "regression: census\tnode")

    def test_a_census_note_that_holds_the_word_regression_fails_its_part(self):
        table = self.r.read("census/res/results.tsv")
        rows = [line for line in table.splitlines(keepends=True) if not line.startswith("shell\t")]
        rows += [f"shell\t{mode}\t{n}\t0\t1\toutput\t-\n" for n in (1, 2) for mode in ("native", "sentry")]
        self.r.write("census/res/results.tsv", "".join(rows))
        for mode in ("native", "sentry"):
            self.r.write(f"census/res/out/shell.{mode}.1.out", "one\ntwo\n")
            self.r.write(f"census/res/out/shell.{mode}.2.out", "one\ntwo REGRESSIONS\n")
        self.assertPasses()
        for mode in ("native", "sentry"):
            self.r.write(f"census/res/out/shell.{mode}.2.out", "one\nthe REGRESSION word\n")
        out = self.assertFails("census", "regression: census\t+the REGRESSION word")
        self.assertNotIn("regression: census\tshell", out)

    def test_a_runtime_argument_of_another_form_fails_its_part(self):
        rt = "python3.12.3"
        runtimes = [f"{t}={self.r.path(f'rt-{t}')},{self.r.path(f'native-{t}', 'res', 'native.tsv')}"
                    for t in gate.RUNTIMES if t != rt]
        code, out = self.gate(self.r.args(**{"--runtime": runtimes + [f"{rt}={self.r.path(f'rt-{rt}')}"]}))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, re.compile(rf"^FAIL\s+runtime {re.escape(rt)}\s+'{re.escape(rt)}=.*' is not "
                                         r"NAME=RUN_DIR,NATIVE_TSV\[,REFERENCE_TSV\]", re.M))
        self.assertNotIn(f"runtime {rt}         not run", out)
        self.assertRegex(out, re.compile(r"^pass\s+runtime go1\.22\s", re.M))
        self.assertTrue(out.endswith("SENTRY REGRESSION FAILS\n"), out)
        self.assertFails("runtime ruby3.3", "'ruby3.3=a,b' is not NAME=RUN_DIR,NATIVE_TSV[,REFERENCE_TSV] with NAME one of",
                         self.r.args() + ["--runtime", "ruby3.3=a,b"])

    def test_a_run_again_is_named_before_the_verdict(self):
        out = self.assertPasses()
        self.assertNotIn("ran again", out)
        before = self.r.path("gate.before-rerun-1.txt")
        out = self.assertPasses(self.r.args() + ["--ran-again", "rt-java21", "--gate-before", before])
        lines = out.splitlines()
        self.assertEqual(lines[-2], f"note  ran again with the same builds: rt-java21; the gate of the runs before: {before}")
        self.assertEqual(lines[-1], "SENTRY REGRESSION PASSES")

    def test_a_fault_of_the_guest_kernel_fails_its_part(self):
        fault = "[   12.345678] BUG: kernel NULL pointer dereference, address: 0000000000000008"
        self.r.write("census/run.log", f"guest-ready\n{fault}\nGUEST_DONE\n")
        out = self.assertFails("census", "the guest's kernel reported a fault")
        self.assertIn(f"      {fault}\n", out)

    def test_a_program_line_before_a_kernel_report_hides_no_fault(self):
        line = "progress 10 failed 0[   45.399111] WARNING: CPU: 3 PID: 1 at kernel/sched/core.c:10 f+0x1/0x2"
        self.r.write("lock-order/run.log", f"guest-ready\n{line}\nGUEST_DONE\n")
        self.assertFails("lock-order", "the guest's kernel reported a fault")


FAULTS = (
    "Kernel panic - not syncing: Fatal exception",
    "[   12.345678] Oops: general protection fault, probably for non-canonical address 0xdead: 0000 [#1] SMP",
    "[    1.000000] BUG: kernel NULL pointer dereference, address: 0000000000000008",
    "[    3.141592][    T1] WARNING: CPU: 0 PID: 1 at mm/page_alloc.c:4000 f+0x1/0x2",
    "[    7.000001][   C3] general protection fault, probably for non-canonical address 0xdead: 0000",
    "KASAN: use-after-free in aspace_enter+0x10/0x20",
    "[   45.399111] Call Trace:",
    "progress 10 failed 0[   45.399111] WARNING: CPU: 1 PID: 77 at kernel/sched/core.c:1 f+0x0/0x0",
    "BUG: soft lockup - CPU#3 stuck for 22s! [python3:123]",
)
QUIET = (
    "Spectre V2 : WARNING: Unprivileged eBPF is enabled with eIBRS on, data leaks possible via Spectre v2 BHB attacks!",
    "[    5.000000] traps: python3[123] general protection fault ip:7f00 sp:7ffc error:0 in libc.so.6",
    "test_Oops (test.test_faults.Faults.test_Oops) ... ok",
    "[ RUN      ] KernelTest.BUG:",
    "the gate prints Kernel panic only after a fault",
    "[   12.000000] random: crng init done",
    "PASS: test_kernel_panic_handler Call Trace: none",
)


class ParseTest(unittest.TestCase):
    def test_every_regression_counts_whatever_its_reason(self):
        found = gate.regressions([
            "pass natively and in the sentry: 3; known failures: 0",
            "REGRESSION: a_test\tSuite.Case (status 1)",
            "REGRESSION: python3.12.3\ttest_x::A.test_f(x) (skips)",
            "REGRESSION a line of another form",
        ])
        self.assertEqual(found, [
            ("a_test", "Suite.Case", "status 1"),
            ("python3.12.3", "test_x::A.test_f(x)", "skips"),
            ("?", "REGRESSION a line of another form", "a line the gate does not read"),
        ])

    def test_a_census_line_is_bad_where_the_word_regression_stands_in_it(self):
        names, notes, verdicts = gate.census_lines([
            "workload         verdict      runs (mode round: status seconds)",
            "shell            REGRESSION   n1:0 1s s1:1 1s",
            "    round 1: the output differs from the native one:",
            "    +a line that says REGRESSION in the middle",
            "    -REGRESSIONS, NO-REGRESSION and REGRESSION: are other words",
            "node             flaky        n1:0 1s s1:124 1s n2:0 1s s2:0 1s",
            "curl             native-fail  n1:7 1s s1:7 1s",
            "git              pass         n1:0 1s s1:0 1s",
            "workloads 4, regressions 1 REGRESSION ",
        ])
        self.assertEqual(names, ["shell", "+a line that says REGRESSION in the middle"])
        self.assertEqual(notes, ["flaky: node (n1:0 1s s1:124 1s n2:0 1s s2:0 1s)", "no answer: curl (n1:7 1s s1:7 1s)"])
        self.assertEqual(verdicts, {"shell": "REGRESSION", "node": "flaky", "curl": "native-fail", "git": "pass"})

    def test_what_is_a_fault_of_the_guest_kernel(self):
        for line in FAULTS + QUIET:
            fault = line in FAULTS
            self.assertEqual(bool(gate.KERNEL_FAULT.search(line)), fault, line)
            grep = subprocess.run(["grep", "-qE", gate.KERNEL_FAULT.pattern], input=line + "\n", text=True)
            self.assertEqual(grep.returncode == 0, fault, f"grep -E: {line}")

    def test_each_guest_script_holds_the_gate_expression(self):
        for script in SHELL_COPIES:
            with open(os.path.join(HERE, script)) as f:
                found = re.findall(r"^\s*KERNEL_FAULT='([^']*)'$", f.read(), re.M)
            self.assertEqual(found, [gate.KERNEL_FAULT.pattern], script)

    def test_each_guest_boots_so_that_an_oops_ends_it_and_reaches_its_log(self):
        for script in SHELL_COPIES:
            with open(os.path.join(HERE, script)) as f:
                lines = re.findall(r'-append "([^"]*)"', f.read())
            self.assertTrue(lines, script)
            for line in lines:
                words = line.split()
                self.assertIn("oops=panic", words, script)
                self.assertIn("loglevel=5", words, script)
                self.assertNotIn("quiet", words, script)


if __name__ == "__main__":
    unittest.main()

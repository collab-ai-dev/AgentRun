#!/usr/bin/env python3
"""Tests of the report of a PVM host's checks, with a made-up node binary and made-up reports."""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "pvm-acceptance.py")
spec = importlib.util.spec_from_file_location("pvm_acceptance", SCRIPT)
pvm = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pvm)

NODE_FILE = '[node]\nkernel = "not this one"\n\n[vmm.firecracker]\nbinary = "/opt/fc"\nkernel = "/opt/pvm"\n'
PASSED = {"passed": True, "refusals": [], "host": {"kvm_abi": "linux-6.12-pvm", "meltdown": "Not affected"}}
REFUSED = {"passed": False, "refusals": ["its configuration lacks CONFIG_PVM_GUEST=y, CONFIG_X86_PIE=y"]}
# Says what the node file it is given makes of the host.
NODE = f"""#!{sys.executable}
import sys
text = open(sys.argv[sys.argv.index("--config") + 1]).read()
print({json.dumps(json.dumps(REFUSED))} if "/hardware" in text else {json.dumps(json.dumps(PASSED))})
"""


class Report(unittest.TestCase):
    def run_script(self, *more, drills=pvm.DRILLS):
        with tempfile.TemporaryDirectory() as at:
            def write(name, text):
                path = os.path.join(at, name)
                with open(path, "w", encoding="utf-8") as out:
                    out.write(text)
                return path

            node = write("agentrund", NODE)
            os.chmod(node, 0o755)
            write("regression.tsv", "# name\tstatus\n" + "".join(f"{d}\tPASS\t9\t0\t0\t0\t0\tRESULT 0\n" for d in drills))
            also = write("also", "".join(json.dumps(one) + "\n" for one in more))
            out = os.path.join(at, "out")
            done = subprocess.run(
                [sys.executable, SCRIPT, "--agentrund", node, "--config", write("node.toml", NODE_FILE),
                 "--hardware-kernel", "/hardware", "--regression", at, "--also", also, "--output", out,
                 "--bench", write("bench", json.dumps({"kvm": {"modules": ["kvm_pvm"]}, "metrics": {"a": 1}}))],
                capture_output=True, text=True, check=False,
            )
            self.assertIn(done.returncode, (0, 1), done.stderr)
            with open(out, encoding="utf-8") as text:
                lines = {one["drill"]: one["status"] for one in map(json.loads, text)}
        return done.returncode, lines

    def test_a_check_that_nobody_took_is_no_pass(self):
        code, lines = self.run_script()
        self.assertEqual(code, 1)
        self.assertEqual({d for d, status in lines.items() if status == "not-run"}, set(pvm.BY_HAND))
        self.assertTrue(all(status == "pass" for d, status in lines.items() if d not in pvm.BY_HAND), lines)

    def test_every_check_taken_passes(self):
        code, lines = self.run_script(*({"drill": d, "status": "pass"} for d in pvm.BY_HAND))
        self.assertEqual((code, set(lines.values())), (0, {"pass"}))

    def test_a_drill_that_the_regression_left_out_is_seen(self):
        _, lines = self.run_script(drills=pvm.DRILLS[1:])
        self.assertEqual(lines[pvm.DRILLS[0]], "not-run")

    def test_a_hardware_host_and_an_accepted_kernel_fail(self):
        hardware = {**PASSED, "host": {"kvm_abi": "linux-6.8", "meltdown": "Not affected"}}
        self.assertEqual(pvm.host_line(hardware)["status"], "fail")
        self.assertEqual(pvm.host_line({**PASSED, "passed": False})["status"], "fail")
        self.assertEqual(pvm.refused_kernel_line(PASSED)["status"], "fail")
        self.assertEqual(pvm.bench_line({"kvm": {"modules": ["kvm_intel"]}})["status"], "fail")

    def test_only_firecracker_s_kernel_is_replaced(self):
        text = pvm.with_kernel(NODE_FILE, "/other")
        self.assertIn('kernel = "not this one"', text)
        self.assertIn('kernel = "/other"', text)
        self.assertNotIn("/opt/pvm", text)
        with self.assertRaises(SystemExit):
            pvm.with_kernel("[vmm.firecracker]\n", "/other")

    def test_an_unknown_check_is_refused(self):
        with self.assertRaises(SystemExit):
            pvm.by_hand([{"drill": "tsk", "status": "pass"}])


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Tests of the shell doctor's check of the module that serves /dev/kvm, over a made-up /sys and
/proc: what a host can have of kvm_pvm and of a vendor module, and what the node then does."""

import os
import subprocess
import tempfile
import unittest

LIB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "pvm-lib.sh")
SHELL = r"""
set -euo pipefail
record() { printf '%s %s: %s\n' "$1" "$2" "$3"; }
. "$1"
check_pvm "$2" "$3"
"""


def doctor(loaded, installed, cmdline="quiet", meltdown="Not affected"):
    """The records of a host with the modules `loaded`."""
    with tempfile.TemporaryDirectory() as at:
        for module in loaded:
            os.makedirs(os.path.join(at, "sys/module", module))
        cpu = os.path.join(at, "sys/devices/system/cpu/vulnerabilities")
        os.makedirs(cpu)
        os.makedirs(os.path.join(at, "proc"))
        for path, text in ((os.path.join(cpu, "meltdown"), meltdown), (os.path.join(at, "proc/cmdline"), cmdline)):
            with open(path, "w", encoding="utf-8") as out:
                out.write(text + "\n")
        done = subprocess.run(
            ["bash", "-c", SHELL, "doctor", LIB, at, "1" if installed else "0"],
            check=True, capture_output=True, text=True,
        )
    return done.stdout.splitlines()


class PvmDoctor(unittest.TestCase):
    def test_kvm_pvm_alone_is_a_pvm_node(self):
        (line,) = doctor(["kvm", "kvm_pvm"], True)
        self.assertTrue(line.startswith("PASS kvm-pvm: kvm_pvm alone serves /dev/kvm"), line)
        passed, warned = doctor(["kvm", "kvm_pvm"], True, meltdown="Vulnerable")
        self.assertTrue(passed.startswith("PASS"), passed)
        self.assertTrue(warned.startswith("WARN meltdown"), warned)

    def test_both_kinds_loaded_fail(self):
        for vendor in ("kvm_intel", "kvm_amd"):
            (line,) = doctor(["kvm", "kvm_pvm", vendor], True)
            self.assertTrue(line.startswith("FAIL"), line)
            self.assertIn(f"blacklist {vendor}", line)

    def test_a_vendor_module_beside_an_unloaded_kvm_pvm_is_a_hardware_node(self):
        (line,) = doctor(["kvm", "kvm_intel"], True)
        self.assertTrue(line.startswith("WARN"), line)
        self.assertIn("a hardware node", line)

    def test_an_unloaded_kvm_pvm_names_what_keeps_it_out(self):
        (line,) = doctor(["kvm"], True)
        self.assertTrue(line.startswith("FAIL"), line)
        self.assertTrue(line.endswith("the boot arguments lack nokaslr"), line)
        (line,) = doctor(["kvm"], True, "quiet nokaslr", "Mitigation: PTI")
        self.assertNotIn("nokaslr", line)
        self.assertIn("pti=off (only where", line)
        (line,) = doctor(["kvm"], True, "nokaslr", "Vulnerable")
        self.assertTrue(line.endswith("no KVM module is loaded"), line)

    def test_a_kernel_without_kvm_pvm(self):
        (line,) = doctor(["kvm", "kvm_amd"], False)
        self.assertTrue(line.startswith("PASS kvm-pvm: kvm_amd serves"), line)
        # The check that /dev/kvm opens says that there is no KVM.
        self.assertEqual(doctor([], False), [])


if __name__ == "__main__":
    unittest.main()

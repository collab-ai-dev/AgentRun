#!/usr/bin/env python3
"""Tests of the regression's list, without a host: every drill it names can be started as it is named,
no mode of the cell drill is left out in silence, and a change picks the drills it can break."""

import os
import re
import subprocess
import tempfile
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(SCRIPTS)


def read(name):
    with open(os.path.join(SCRIPTS, name)) as handle:
        return handle.read()


TEXT = read("regression.sh")
FUNCTIONS = "\n".join(
    re.search(rf"^{name}\(\) \{{.*?^\}}$", TEXT, re.M | re.S).group(0)
    for name in (
        "drill_planes",
        "reg_tag",
        "reg_script",
        "reg_drills_of",
        "reg_changed",
        "reg_alone",
        "reg_by_weight",
        "reg_argv",
        "reg_missing",
        "reg_verdict",
    )
)
DRILLS = re.search(r"^REG_DRILLS=\((.*?)^\)$", TEXT, re.M | re.S).group(0)


def bash(script, *args, cwd=ROOT, stdin=""):
    ran = subprocess.run(
        ["bash", "-uc", f"{DRILLS}\n{FUNCTIONS}\n{script}", "test", *args],
        capture_output=True, text=True, cwd=cwd, input=stdin,
    )
    if ran.returncode != 0:
        raise AssertionError(f"exit {ran.returncode}: {ran.stderr}")
    return ran.stdout.split("\n")[:-1]


NAMES = bash('printf "%s\\n" "${REG_DRILLS[@]}"')

# What a run fills in before it starts a drill.
INPUTS = r"""
tree=. tools=T rootfs=R firecracker=F kernel=K cloud_hv=CH cloud_hv_kernel=CK probe_v4=4 probe_v6=6 dns_resolver=D
tools_envd=E oci_cache=O aio_release=X handoff_stops="" store_postgres=PG postgres_stop=STOP postgres_start=START
android_kernel=AK android_oci=AO macos_inputs=MI
"""


def argv(name):
    return bash(INPUTS + 'reg_argv "$1" IMG MNT REP; printf "%s\\n" "${REG_ARGV[@]}"', name)


def usage_options(script):
    """The options that a drill's own argument loop takes."""
    options = set()
    for arm in re.findall(r"^\s+((?:-[-a-z0-9]+)(?: \| -[-a-z0-9]+)*)\)", read(script), re.M):
        options.update(word for word in arm.split(" | ") if word.startswith("--"))
    return options


class List(unittest.TestCase):
    def test_every_name_is_there_once_and_has_a_script_a_tag_and_planes(self):
        self.assertEqual(len(NAMES), len(set(NAMES)))
        tags = [bash('reg_tag "$1"', name)[0] for name in NAMES]
        self.assertEqual(len(tags), len(set(tags)), "two drills share a mount name")
        for name in NAMES:
            script = bash('reg_script "$1"', name)[0]
            self.assertTrue(os.path.exists(os.path.join(ROOT, script)), f"{name}: no {script}")
            self.assertIn(bash('drill_planes "$1"', name)[0], {"0", "1", "2", "3"})

    def test_a_drill_is_started_with_options_its_script_takes(self):
        for name in NAMES:
            line = argv(name)
            script = next(os.path.basename(word) for word in line if word.endswith("-acceptance.sh"))
            known = usage_options(script)
            given = {word for word in line if word.startswith("--")}
            self.assertFalse(given - known, f"{name}: {script} does not take {given - known}")

    def test_the_nodes_of_a_cell_are_the_planes_that_are_claimed_for_it(self):
        for name in NAMES:
            line = argv(name)
            if "--nodes" in line:
                self.assertEqual(line[line.index("--nodes") + 1], bash('drill_planes "$1"', name)[0], name)

    def test_no_mode_of_the_cell_drill_is_left_out_in_silence(self):
        offered = usage_options("managed-cell-acceptance.sh") - {"--help"}
        used = {word for name in NAMES for word in argv(name) if word.startswith("--")}
        used.add("--handoff-stops")
        block = re.search(r"^# The options of the cell drill.*?(?=^[^#])", TEXT, re.M | re.S).group(0)
        named = set(re.findall(r"--[a-z0-9-]+", block))
        self.assertEqual(sorted(offered - used - named), [], "neither used by a drill nor named with a reason")
        self.assertEqual(sorted(named & used), [], "named as unused, and used")


class Missing(unittest.TestCase):
    """What a run lacks is said, by the drill's name: a drill that did not run is a row of the report."""

    def reason(self, name, **given):
        inputs = {
            "ch_missing": "", "e2b_missing": "", "e2b_skip": "", "store_postgres": "PG", "postgres_stop": "S",
            "aio_release": "X", "android_kernel": "", "android_oci": "", "macos_inputs": "", **given,
        }
        lines = "\n".join(f"{key}={value}" for key, value in inputs.items())
        # An associative array of layouts that could not be saved: none.
        return bash(f'{lines}\noci_missing=()\nreg_missing "$1" || echo RUNS', name)[0]

    def test_the_android_drills_say_that_their_images_are_missing(self):
        for name in ("android", "cell-android"):
            for given in ({}, {"android_kernel": "K"}, {"android_oci": "O"}):
                self.assertTrue(self.reason(name, **given).startswith("SKIP not run: images missing"), (name, given))
            self.assertEqual(self.reason(name, android_kernel="K", android_oci="O"), "RUNS")

    def test_the_macos_drill_says_what_it_lacks(self):
        self.assertTrue(self.reason("macos").startswith("SKIP not run: images missing"))
        self.assertEqual(self.reason("macos", macos_inputs="M"), "RUNS")
        self.assertEqual(self.reason("macos", macos_inputs="M", ch_missing="B"), "FAIL missing: B")


# A file of the design pages that is no page.
PAGES_FILE = os.path.join("docs", "schema.json")


class Changed(unittest.TestCase):
    def picks(self, *files):
        with tempfile.TemporaryDirectory() as tree:
            git = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "-C", tree]
            subprocess.run([*git, "init", "-q"], check=True)
            subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "base"], check=True)
            for file in files:
                path = os.path.join(tree, file)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "w") as out:
                    out.write("changed\n")
            return bash('reg_changed "$1" HEAD', tree)

    def test_a_change_picks_what_it_can_break(self):
        self.assertEqual(self.picks("a.md", PAGES_FILE, "crates/control-plane/sim/src/x.rs"), [])
        self.assertEqual(self.picks("crates/control-plane/collector/src/x.rs"), ["cell-collection"])
        self.assertIn("cell-host-loss", self.picks("crates/control-plane/admin/src/x.rs"))
        for file in ("crates/runtime/egress/src/x.rs", "crates/runtime/net/src/x.rs"):
            network = self.picks(file)
            self.assertLessEqual({"native-egress", "native-epoch", "linux-kvm"}, set(network), file)
            self.assertNotIn("disk-pressure", network, file)
        self.assertIn("cell-postgres", self.picks("crates/control-plane/store/src/x.rs"))
        for file in ("node/src/versions/x.rs", "node/src/entry/version_x.rs", "chains/src/versions/x.rs"):
            self.assertEqual(
                self.picks(f"crates/runtime/{file}"),
                [name for name in NAMES if name.startswith(("linux-kvm", "cell-versions"))],
                file,
            )
        self.assertEqual(
            self.picks("scripts/paged-checkpoint-acceptance.sh"),
            [name for name in NAMES if name.startswith("paged-")],
        )

    def test_a_file_the_table_does_not_know_picks_every_drill(self):
        for file in ("crates/runtime/node/src/x.rs", "crates/common/identity/src/x.rs", "Cargo.lock", "new/thing"):
            self.assertEqual(self.picks("a.md", PAGES_FILE, file), NAMES, file)

    def test_the_table_names_drills_that_exist(self):
        body = re.search(r"^reg_drills_of\(\) \{.*?^\}$", TEXT, re.M | re.S).group(0)
        named = {word for line in re.findall(r"echo ([a-z0-9 -]+) ;;", body) for word in line.split()}
        self.assertGreater(len(named), 10)
        self.assertEqual(sorted(named - set(NAMES) - {"all", "none"}), [])


class Order(unittest.TestCase):
    def test_the_longest_of_the_base_starts_first_else_the_most_nodes(self):
        queue = "cell\ncell-fault\ncell-warm\nclass\n"
        self.assertEqual(bash('reg_by_weight ""', stdin=queue), ["cell-warm", "cell-fault", "cell", "class"])
        with tempfile.TemporaryDirectory() as base:
            with open(os.path.join(base, "regression.tsv"), "w") as out:
                out.write("# name\tstatus\tseconds\nclass\tPASS\t900\ncell\tPASS\t30\ncell-warm\tSKIP\t-\n")
            order = bash('reg_by_weight "$1"', base, stdin=queue)
        self.assertEqual(order, ["class", "cell", "cell-warm", "cell-fault"])

    def test_what_measures_the_host_runs_alone(self):
        alone = [name for name in NAMES if bash(f"reg_alone {name} && echo alone || echo beside") == ["alone"]]
        self.assertEqual(alone, ["linux-kvm", "linux-kvm-cloudhv", "cell-burst"])


class Scratch(unittest.TestCase):
    def test_a_run_reads_no_verdict_of_an_earlier_one_in_its_directory(self):
        made = TEXT.index('mkdir -p "${run}/pids" "${run}/rows"')
        self.assertIn('\nrm -rf "${run}"\n', TEXT[TEXT.index('\nrun="${scratch_dir}/run"\n'):made])


class Verdict(unittest.TestCase):
    """What the runner says of a drill that passed, read from the drill's log."""

    OTHER = "NOTE WARN not alone on this host at end: a node of someone else"
    PAST = "NOTE WARN the create level is past its baseline (advisory: the host was not attested exclusive)"

    def result(self, item, *lines):
        with tempfile.TemporaryDirectory() as run:
            log = os.path.join(run, "log")
            with open(log, "w") as handle:
                handle.write("".join(f"{line}\n" for line in lines))
            return bash(
                '. "$4"; run="$2"; reg_verdict "$1" 0 "$3"; echo "${REG_RESULT}"',
                item, run, log, os.path.join(SCRIPTS, "acceptance-lib.sh"),
            )[-1]

    def test_a_baseline_is_called_missed_only_where_one_was(self):
        missed = "baseline missed beside another node at end (warning): a node of someone else"
        self.assertEqual(self.result("linux-kvm", self.PAST, self.OTHER), missed)
        self.assertEqual(self.result("linux-kvm-cloudhv", self.PAST, self.OTHER), missed)
        for lines in ((self.OTHER,), (self.PAST,), ()):
            self.assertNotIn("baseline", self.result("linux-kvm", *lines), lines)
        self.assertNotIn("baseline", self.result("network", self.PAST, self.OTHER))


class Profile(unittest.TestCase):
    """What prepare-agentrun-runtime.sh prints, each value with printf %q, reads back as it was."""

    VALUES = ("[2001:db8::1]:443", "192.0.2.1:443", "", "/srv/a b/kernel", "it's", "/srv/plain")

    def test_a_printed_profile_reads_back_as_it_was(self):
        with tempfile.TemporaryDirectory() as scratch:
            profile = os.path.join(scratch, "profile")
            for value in self.VALUES:
                with open(profile, "w") as handle:
                    subprocess.run(["bash", "-c", 'printf "AGENTRUN_PROBE_V6=%q\\n" "$1"', "print", value],
                                   stdout=handle, check=True)
                ran = subprocess.run(
                    ["bash", "-c", '. "$1"; printf "%s" "${AGENTRUN_PROBE_V6}"', "read",
                     os.path.join(SCRIPTS, "acceptance-env.sh")],
                    capture_output=True, text=True,
                    env={"PATH": os.environ["PATH"], "HOME": scratch, "AGENTRUN_ENV_FILE": profile},
                )
                self.assertEqual((ran.returncode, ran.stdout), (0, value), ran.stderr)


if __name__ == "__main__":
    unittest.main()

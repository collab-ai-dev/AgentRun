#!/usr/bin/env python3
"""Runs the E2B SDK's conformance suite with releases of the SDK that are not the qualified one, against the
facade over the simulated backend: what breaks for a client that has a later release is seen before it is.

    e2b-candidate.py [RELEASE]...     each release as pip names it (2.38.0); none is the newest

Each release gets an environment of its own in a temporary directory, with whatever dependencies it asks for.
Prints the cases that failed of each and one line `e2b==<release>: <passed> of <ran> cases passed`; the exit
status is 1 where a case of a release failed, and 2 where a release did not run.
"""

import os
import re
import subprocess
import sys
import tempfile
import venv

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COUNT = re.compile(r"^e2b conformance: (\d+) of (\d+) cases passed \(\d+ skipped; e2b==(\S+)\)", re.M)


def verdict(output, asked):
    """What a run of the suite says of a release: `(status, line)`."""
    counts = COUNT.findall(output)
    if not counts:
        return 2, f"e2b=={asked}: the suite reported no count"
    passed, ran, release = int(counts[-1][0]), int(counts[-1][1]), counts[-1][2]
    if ran == 0 or asked not in ("newest", release):
        return 2, f"e2b=={asked}: the suite ran {ran} cases of e2b=={release}"
    return int(passed != ran), f"e2b=={release}: {passed} of {ran} cases passed"


def suite(release):
    """The suite's whole output under `release` of the SDK."""
    with tempfile.TemporaryDirectory(prefix="agentrun-e2b-") as home:
        venv.create(home, with_pip=True)
        python = os.path.join(home, "bin", "python")
        wanted = "e2b" if release == "newest" else f"e2b=={release}"
        pip = [python, "-m", "pip", "--disable-pip-version-check", "--quiet", "install", "--only-binary=:all:"]
        # The suite reads versions with `packaging`, which not every release of the SDK depends on.
        subprocess.run([*pip, wanted, "packaging"], check=True, stdout=sys.stderr)
        env = dict(os.environ, AGENTRUN_E2B_SDK_PYTHON=python, AGENTRUN_E2B_SDK_CANDIDATE="1")
        test = ["cargo", "test", "--locked", "-p", "agentrun-cp-e2b", "--test", "sdk", "--", "--nocapture"]
        done = subprocess.run(test, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        return done.stdout


def main():
    worst = 0
    for release in sys.argv[1:] or ["newest"]:
        if not re.fullmatch(r"newest|\d+(\.\w+)+", release):
            sys.exit(f"no release of the SDK: {release}")
        try:
            output = suite(release)
        except subprocess.CalledProcessError as error:
            output = f"{error}"
        status, line = verdict(output, release)
        if status == 2:
            print(output[-4000:])
        print("\n".join(re.findall(r"^FAIL .*$", output, re.M) + [line]), flush=True)
        worst = max(worst, status)
    return worst


if __name__ == "__main__":
    sys.exit(main())

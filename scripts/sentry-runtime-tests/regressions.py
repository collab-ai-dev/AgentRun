#!/usr/bin/env python3
"""List the regressions of a runtime suite's sentry run, or the --tests expression that runs them again.

Usage:
    regressions.py NATIVE_TSV SENTRY_TSV [--regex]

Each test is classified as gate.py classifies it, against the known list beside this script.
Without --regex: one `runtime<TAB>test<TAB>status` line per regression, where the status is the
sentry's, followed by ` skip` for a test that skipped in the sentry alone. With --regex: one line
`^(<unit or file>|...)$` for run.sh's --tests, each name escaped, where a case `x::y` picks its unit
`x`; an empty line when there is no regression. Exit 0, or 2 on a usage error.

Standard library only.
"""

import os
import re
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gate  # noqa: E402


def usage():
    sys.stderr.write(__doc__)
    sys.exit(2)


def main(argv):
    regex = "--regex" in argv
    paths = [a for a in argv if a != "--regex"]
    if len(paths) != 2 or any(a.startswith("-") for a in paths):
        usage()
    native, sentry = gate.load(paths[0]), gate.load(paths[1])
    cases, wholes = gate.known(gate.KNOWN)
    found = sorted(k for k, category in gate.classify(native, sentry, cases, wholes).items()
                   if category == "regression")
    if regex:
        units = sorted({test.split("::", 1)[0] for _, test in found})
        print("^(%s)$" % "|".join(re.escape(u) for u in units) if units else "")
        return 0
    for runtime, test in found:
        status, skipped = sentry[(runtime, test)]
        print("%s\t%s\t%d%s" % (runtime, test, status, " skip" if skipped else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

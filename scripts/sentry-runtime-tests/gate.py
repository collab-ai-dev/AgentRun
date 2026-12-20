#!/usr/bin/env python3
"""Classify each test of a runtime suite's sentry run against its native run and the known list.

Usage:
    gate.py NATIVE_TSV SENTRY_TSV [--known FILE] [--gvisor FILE] [--list CATEGORY]

The results files hold `runtime<TAB>test<TAB>status<TAB>seconds[<TAB>skip]` lines. The known list
(default known-failures.tsv beside this script) holds `runtime<TAB>test` or `runtime<TAB>*`. The
labels (default gvisor-excludes.tsv beside this script) hold `runtime<TAB>regex<TAB>reason`: the
tests that gVisor's own runner excludes, which only label the counts.

Each test of the sentry run falls in one category:
    pass            passed natively and in the sentry
    skip-in-sentry  (named for the counts; such a test is known or a regression)
    ran-in-sentry   skipped natively, passed in the sentry
    skip-both       skipped natively and in the sentry
    fail-natively   failed natively: no verdict
    known           failed or skipped in the sentry alone, and listed
    regression      failed or skipped in the sentry alone, and not listed
    sentry-only     no native result: no verdict
A unit's own line (a module's or a package's status) whose failed cases are each known is known.

Prints `<runtime>: N tests (on gVisor's lists of excluded tests: X)` once, naming the run's (first)
runtime, then one count line a category indented by two spaces, `now passes, remove from the list:
<runtime><TAB><test>` for each listed test that passes, and `REGRESSION: <runtime><TAB><test> (skips)`
or `(status S)`. With --list CATEGORY, each test of the category as
`category<TAB>test<TAB>native X<TAB>sentry Y[<TAB>gvisor-excluded]`, where a result is `-` (none),
`skip` or the status. Exit 1 with a regression, else 0; 2 on bad arguments.

Standard library only; regressions.py imports load, classify and known from here.
"""

import os
import re
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "sentry-syscall-tests"))

from compare import known  # noqa: E402

KNOWN = os.path.join(HERE, "known-failures.tsv")
GVISOR = os.path.join(HERE, "gvisor-excludes.tsv")
CATEGORIES = (
    "pass",
    "skip-in-sentry",
    "ran-in-sentry",
    "skip-both",
    "fail-natively",
    "known",
    "regression",
    "sentry-only",
)
ALWAYS = ("pass", "regression")

__all__ = ["CATEGORIES", "GVISOR", "KNOWN", "classify", "excluded", "known", "load"]


def load(path):
    """{(runtime, test): (status, skipped)}; a status that is no integer raises."""
    out = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            fields = line.rstrip("\n").split("\t")
            if len(fields) >= 3:
                out[(fields[0], fields[1])] = (int(fields[2]), len(fields) > 4 and fields[4] == "skip")
    return out


def classify(native, sentry, cases, wholes):
    def own(k):
        if k not in native:
            return "sentry-only"
        (ns, nskip), (ss, sskip) = native[k], sentry[k]
        if ns != 0:
            return "fail-natively"
        if ss == 0 and not sskip:
            return "ran-in-sentry" if nskip else "pass"
        if ss == 0 and nskip:
            return "skip-both"
        return "known" if k in cases or k[0] in wholes else "regression"

    out = {k: own(k) for k in sentry}
    # A unit's own line follows its cases: known when each of its failed cases is known.
    failed = {}
    for (runtime, test), category in out.items():
        if "::" in test and category in ("known", "regression"):
            failed.setdefault((runtime, test.split("::", 1)[0]), []).append(category)
    for k, category in out.items():
        if category == "regression" and "::" not in k[1]:
            of_unit = failed.get(k)
            if of_unit and all(c == "known" for c in of_unit):
                out[k] = "known"
    return out


def excluded(path):
    """{runtime: compiled alternation of gVisor's exclusions}, each matched in full."""
    exprs = {}
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            fields = line.rstrip("\n").split("\t")
            if len(fields) >= 2:
                exprs.setdefault(fields[0], []).append(fields[1])
    return {r: re.compile("|".join(f"(?:{e})" for e in es)) for r, es in exprs.items()}


def shown(result):
    if result is None:
        return "-"
    status, skipped = result
    return "skip" if skipped else str(status)


def main(argv):
    positional, options = [], {"--known": KNOWN, "--gvisor": GVISOR, "--list": None}
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in options:
            if i + 1 >= len(argv):
                print(__doc__.strip(), file=sys.stderr)
                return 2
            options[arg] = argv[i + 1]
            i += 2
        elif arg.startswith("-"):
            print(__doc__.strip(), file=sys.stderr)
            return 2
        else:
            positional.append(arg)
            i += 1
    if len(positional) != 2 or (options["--list"] is not None and options["--list"] not in CATEGORIES):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    native, sentry = load(positional[0]), load(positional[1])
    cases, wholes = known(options["--known"])
    labels = excluded(options["--gvisor"])
    out = classify(native, sentry, cases, wholes)

    def labelled(k):
        expr = labels.get(k[0])
        return bool(expr and expr.fullmatch(k[1]))

    # A run is one runtime's: one header names it, and the count lines below it are indented.
    runtimes = sorted({k[0] for k in out})
    print(f"{runtimes[0] if runtimes else '-'}: {len(out)} tests "
          f"(on gVisor's lists of excluded tests: {sum(map(labelled, out))})")
    for category in CATEGORIES:
        of = [k for k in out if out[k] == category]
        if of or category in ALWAYS:
            print(f"  {category}: {len(of)} (on gVisor's lists: {sum(map(labelled, of))})")
    for k in sorted(cases):
        if sentry.get(k) == (0, False):
            print(f"now passes, remove from the list: {k[0]}\t{k[1]}")
    regressions = sorted(k for k, c in out.items() if c == "regression")
    for k in regressions:
        status = sentry[k][0]
        print(f"REGRESSION: {k[0]}\t{k[1]} ({'skips' if status == 0 else f'status {status}'})")
    if options["--list"]:
        for k in sorted(k for k, c in out.items() if c == options["--list"]):
            tail = "\tgvisor-excluded" if labelled(k) else ""
            print(f"{options['--list']}\t{k[1]}\tnative {shown(native.get(k))}\tsentry {shown(sentry[k])}{tail}")
    return 1 if regressions else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

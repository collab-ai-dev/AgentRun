#!/usr/bin/env python3
"""Hold a sentry run of gVisor's syscall tests to a native run and the known-failures list.

Usage:
    compare.py NATIVE_TSV SENTRY_TSV KNOWN_FAILURES [--write]

The results files hold `binary<TAB>case<TAB>status<TAB>seconds` lines. The list holds
`binary<TAB>case` or `binary<TAB>*` (a whole binary); lines that start with # and empty lines are
comments. A missing list is an empty one. A regression is a case with native status 0 and sentry status other than 0 whose binary
and name the list does not hold; a case with no native result is no regression.

Prints `pass natively and in the sentry: P; known failures: K`, then
`now passes, remove from the list: <binary><TAB><case>` for each listed case that the sentry
passes, then `REGRESSION: <binary><TAB><case> (status S)` for each regression. Exit 1 with a
regression, else 0; 2 on bad arguments.

With --write the list is written again: its comments and empty lines, the whole binaries sorted,
then every case of the gap. Use it only while the list holds no single case of its own, or to follow fixes.

Standard library only; runtime gate.py imports known() from here.
"""

import sys


def results(path):
    out = {}
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            fields = line.rstrip("\n").split("\t")
            if len(fields) >= 3:
                out[(fields[0], fields[1])] = int(fields[2])
    return out


def lines_of(path):
    """The lines of a list, or none when there is no list."""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return [line.rstrip("\n") for line in f]
    except FileNotFoundError:
        return []


def known(path):
    """(cases, wholes): the listed (first, second) pairs, and the first fields listed whole."""
    cases, wholes = set(), set()
    for line in lines_of(path):
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) >= 2 and fields[1] == "*":
            wholes.add(fields[0])
        elif len(fields) >= 2:
            cases.add((fields[0], fields[1]))
    return cases, wholes


def comments(path):
    """The lines --write keeps: comments and empty lines, in their order."""
    return [line for line in lines_of(path) if line.startswith("#") or not line.strip()]


def main(argv):
    write = "--write" in argv
    args = [a for a in argv if a != "--write"]
    if len(args) != 3 or any(a.startswith("-") for a in args):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    native, sentry = results(args[0]), results(args[1])
    cases, binaries = known(args[2])
    gap = sorted(k for k, v in sentry.items() if v != 0 and native.get(k) == 0 and k[0] not in binaries)
    if write:
        header = comments(args[2])
        with open(args[2], "w", encoding="utf-8") as f:
            for line in header:
                f.write(line + "\n")
            for b in sorted(binaries):
                f.write(f"{b}\t*\n")
            for b, c in gap:
                f.write(f"{b}\t{c}\n")
        print(f"wrote {len(gap)} cases and {len(binaries)} binaries")
        return 0
    regressions = [k for k in gap if k not in cases]
    fixed = sorted(k for k in cases if sentry.get(k) == 0)
    both = sum(1 for k, v in sentry.items() if v == 0 and native.get(k) == 0)
    print(f"pass natively and in the sentry: {both}; known failures: {len(gap) - len(regressions)}")
    for b, c in fixed:
        print(f"now passes, remove from the list: {b}\t{c}")
    for b, c in regressions:
        print(f"REGRESSION: {b}\t{c} (status {sentry[(b, c)]})")
    return 1 if regressions else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

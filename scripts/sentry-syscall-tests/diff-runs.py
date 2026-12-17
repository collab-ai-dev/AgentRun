#!/usr/bin/env python3
"""Name each case whose status changed between two runs, after a change that reaches every binary.

Usage:
    diff-runs.py BEFORE_TSV AFTER_TSV

Works on the results of gVisor's syscall tests and of the runtime suites alike: each line is
`<binary or runtime><TAB><case or test><TAB><status>...`. Prints `key<TAB>key<TAB>before<TAB>after`
for each case of both runs whose status differs, then `key<TAB>key<TAB>only before` and
`key<TAB>key<TAB>only after`, and a count line on stderr. Exit 1 when any case differs, 0 when none
does, 2 on bad arguments.
"""

import os
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import compare  # noqa: E402


def main(argv):
    if len(argv) != 2 or any(a.startswith("-") for a in argv):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    before, after = compare.results(argv[0]), compare.results(argv[1])
    both = sorted(set(before) & set(after))
    differ = [k for k in both if before[k] != after[k]]
    only_before = sorted(set(before) - set(after))
    only_after = sorted(set(after) - set(before))
    for k in differ:
        print(f"{k[0]}\t{k[1]}\t{before[k]}\t{after[k]}")
    for k in only_before:
        print(f"{k[0]}\t{k[1]}\tonly before")
    for k in only_after:
        print(f"{k[0]}\t{k[1]}\tonly after")
    print(
        f"cases in both: {len(both)}; differ: {len(differ)}; only before: {len(only_before)}; "
        f"only after: {len(only_after)}",
        file=sys.stderr,
    )
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

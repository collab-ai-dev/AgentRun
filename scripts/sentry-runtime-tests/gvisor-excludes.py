#!/usr/bin/env python3
"""Write gVisor's lists of excluded runtime tests as this runner's test names, as regexes.

Usage:
    gvisor-excludes.py --gvisor DIR > scripts/sentry-runtime-tests/gvisor-excludes.tsv

DIR is a gVisor checkout at the runtime images' pin. The script reads
test/runtimes/exclude/{go1.22,java21,nodejs22.2.0}.csv and the `var exclude` map of
test/runtimes/proctor/lib/python.go, and prints `runtime<TAB>expression<TAB>reason`, where the
expression is a full-match regex of a test name as guest_runner.py records it:

    go1.22        ^(<name>|<package>::.*)$      the unit, or any test of its package
    java21        ^<name>(#.*)?$                the test file, or any of its ids
    nodejs22.2.0  ^<name>$                      the test file
    python3.12.3  ^<module>::(.*\\.)?(<case>)$  the module escaped, gVisor's case expression kept
                                                as a regex

A Python case's reason is the trailing `// note` on its own line, else the last full-line comment
before it, else "excluded".

These names only label the tests (gate.py counts them apart); they excuse nothing.
"""

import csv
import os
import re
import sys

HEADER = (
    "# The tests that gVisor's runtime runs exclude, written by gvisor-excludes.py from\n"
    "# gVisor's test/runtimes; gate.py counts them apart. Do not edit: write it again.\n"
)
CSV_RUNTIMES = ("go1.22", "java21", "nodejs22.2.0")
PYTHON = "python3.12.3"

MAP_START = re.compile(r"^var exclude = map\[string\]\[\]string\{\s*$")
MODULE = re.compile(r'^\s*"([^"]+)":\s*\{(.*)$')
COMMENT = re.compile(r"^\s*//\s?(.*?)\s*$")
CASE = re.compile(r'"((?:[^"\\]|\\.)*)"')


def usage():
    sys.stderr.write(__doc__)
    sys.exit(2)


def go_unescape(body):
    """The body of a Go interpreted string literal: each escaped character stands for itself."""
    return re.sub(r"\\(.)", r"\1", body)


def csv_rows(path):
    out = []
    with open(path, newline="") as f:
        for row in csv.reader(f):
            if not row or not row[0].strip() or row[0].strip() == "test name":
                continue
            name = row[0].strip()
            reason = ", ".join(c.strip() for c in row[1:] if c.strip()) or "excluded"
            out.append((name, reason))
    return out


def expression(runtime, name):
    if runtime == "go1.22":
        package = name.split(":", 1)[0]
        return f"^({re.escape(name)}|{re.escape(package)}::.*)$"
    if runtime == "java21":
        return f"^{re.escape(name)}(#.*)?$"
    return f"^{re.escape(name)}$"


def python_rows(path):
    """The cases of python.go's exclude map. A comment line sets the reason of the cases after it;
    a trailing note after a case's string is the reason of that line's cases alone."""
    out = []
    inside = False
    module = None
    reason = "excluded"
    with open(path) as f:
        for line in f:
            line = line.rstrip("\n")
            if not inside:
                inside = bool(MAP_START.match(line))
                continue
            if line.startswith("}"):
                break
            m = COMMENT.match(line)
            if m:
                reason = m.group(1) or reason
                continue
            m = MODULE.match(line)
            if m:
                module, rest = m.group(1), m.group(2)
            else:
                rest = line
            # A trailing note after a case's string is the reason of that line's cases; it sets no
            # reason for the lines after it.
            note = rest.find("//", rest.rfind('"') + 1)
            code = rest if note < 0 else rest[:note]
            own = rest[note + 2:].strip() if note >= 0 else ""
            for body in CASE.findall(code):
                if module is None:
                    sys.exit(f"gvisor-excludes: a case outside any module in {path}: {line.strip()}")
                case = go_unescape(body)
                out.append((f"^{re.escape(module)}::(.*\\.)?({case})$", own or reason))
    if not inside:
        sys.exit(f"gvisor-excludes: {path} holds no `var exclude` map")
    return out


def main(argv):
    if len(argv) != 2 or argv[0] != "--gvisor":
        usage()
    root = argv[1]
    if not os.path.isdir(os.path.join(root, "test", "runtimes")):
        sys.exit(f"gvisor-excludes: {root} holds no test/runtimes")
    rows = []
    for runtime in CSV_RUNTIMES:
        for name, reason in csv_rows(os.path.join(root, "test", "runtimes", "exclude", runtime + ".csv")):
            rows.append((runtime, expression(runtime, name), reason))
    for expr, reason in python_rows(os.path.join(root, "test", "runtimes", "proctor", "lib", "python.go")):
        rows.append((PYTHON, expr, reason))
    for runtime, expr, reason in rows:
        try:
            re.compile(expr)
        except re.error as e:
            sys.exit(f"gvisor-excludes: {runtime} {expr!r} does not compile: {e}")
        if "\t" in expr or "\t" in reason or "\n" in reason:
            sys.exit(f"gvisor-excludes: {runtime} {expr!r} holds a tab or a new line")
    sys.stdout.write(HEADER)
    for runtime, expr, reason in rows:
        sys.stdout.write(f"{runtime}\t{expr}\t{reason}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

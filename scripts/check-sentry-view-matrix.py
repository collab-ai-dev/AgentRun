#!/usr/bin/env python3
"""Holds each call of the sentry's call table to the census's matrix of mount rules.

The sentry's table is the set of calls that `CallTable::handle` and `CallTable::refuse` register below
crates/sentry/sentry-kernel/src. The matrix probe (scripts/sentry-census/w/view-matrix-probe.c) names the
system call that each of its OP, XOP and BOP rows makes, and lists the calls of its scenarios in
SCENARIO_CALLS. The exemptions (scripts/sentry-census/view-matrix-exempt.tsv) name, with a reason, each
call whose answer no rule of a mount changes. Every call of the table is made by the matrix or exempt,
never both, and every made or exempt call is a call of the table: a call that the table gains fails
this check until the matrix makes it or an exemption argues why no rule of a mount applies to it.

Usage: check-sentry-view-matrix.py [REPO_ROOT]   (default: the parent of this script's directory)
Exit status: 0 when the matrix holds, 1 when it does not, 2 for a bad command line.
"""

import os
import re
import sys

TABLE_DIR = os.path.join("crates", "sentry", "sentry-kernel", "src")
PROBE = os.path.join("scripts", "sentry-census", "w", "view-matrix-probe.c")
EXEMPT = os.path.join("scripts", "sentry-census", "view-matrix-exempt.tsv")

REGISTRATION = re.compile(r"\.(?:handle|refuse)\(\s*([^,()]+?)\s*,")
LOOP = re.compile(r"\bfor\s+([a-z_][a-z0-9_]*)\s+in\s+\[([^\]]*)\]\s*\{")
NR = re.compile(r"nr::([A-Z][A-Z0-9_]*)")
IDENT = re.compile(r"[a-z_][a-z0-9_]*")
ROW = re.compile(r'\b[XB]?OP\(\s*(?:[A-Z_|\s]+,\s*)?"[^"]+",\s*"([a-z0-9_]+)"')
SCENARIO = re.compile(r'static\s+const\s+char\s+SCENARIO_CALLS\[\]\s*=\s*"([^"]*)"\s*;')
REASONS = re.compile(r"#\s*The reasons:")
REASON = re.compile(r"# {3}([a-z-]+)(?:\s|$)")
CALL_NAME = re.compile(r"[a-z0-9_]+")

# Arms of the table that are no calls of the guest. None is registered through `handle` or
# `refuse`: the probe arms of a build with the watchdog's feature sit outside the table.
NOT_CALLS = frozenset()

# What starts a literal or a comment in Rust or C source.
SPECIAL = re.compile(r'//|/\*|"|\'|\b(?:br|r)#*"')
CHAR = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|[^\n])|[^\\'\n])'")
RAW = re.compile(r'(?:br|r)(#*)"')


def scan(text, rust=True):
    """The text with each comment blanked (its newlines kept), and the same text with the inside of
    each string and character literal blanked too. Both keep every offset of the text."""
    code, skeleton, i, n = [], [], 0, len(text)

    def blank(s):
        return re.sub(r"[^\n]", " ", s)

    while i < n:
        m = SPECIAL.search(text, i)
        if not m:
            code.append(text[i:])
            skeleton.append(text[i:])
            break
        code.append(text[i : m.start()])
        skeleton.append(text[i : m.start()])
        i, tok = m.start(), m.group(0)
        if tok == "//":
            j = text.find("\n", i)
            j = n if j < 0 else j
            code.append(blank(text[i:j]))
            skeleton.append(blank(text[i:j]))
        elif tok == "/*":
            depth, j = 1, i + 2
            while j < n and depth:
                if rust and text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            code.append(blank(text[i:j]))
            skeleton.append(blank(text[i:j]))
        elif tok == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            j = min(j + 1, n)
            code.append(text[i:j])
            skeleton.append('"' + blank(text[i + 1 : j - 1]) + text[j - 1 : j] if j - i > 1 else text[i:j])
        elif tok == "'":
            c = CHAR.match(text, i)
            j = c.end() if c else i + 1
            code.append(text[i:j])
            skeleton.append(blank(text[i:j]) if c else text[i:j])
        elif rust:
            end = '"' + RAW.match(text, i).group(1)
            j = text.find(end, m.end())
            j = n if j < 0 else j + len(end)
            code.append(text[i:j])
            skeleton.append(blank(text[i:j]))
        else:
            j = m.end() - 1
            code.append(text[i:j])
            skeleton.append(text[i:j])
        i = j
    return "".join(code), "".join(skeleton)


def strip_comments(text, rust=True):
    """The text with each comment blanked; string literals stay intact."""
    return scan(text, rust)[0]


def closing(skeleton, at):
    """The offset of the brace that closes the one at `at`."""
    depth = 0
    for j in range(at, len(skeleton)):
        if skeleton[j] == "{":
            depth += 1
        elif skeleton[j] == "}":
            depth -= 1
            if depth == 0:
                return j
    return len(skeleton)


def registered(text, path):
    """The calls that one source file registers in the table, as {call: where}, and the errors."""
    # Matched on the skeleton, so that no comment and no string literal reads as a registration.
    _, skeleton = scan(text)
    loops = [(m.group(1), m.group(2), m.end() - 1, closing(skeleton, m.end() - 1)) for m in LOOP.finditer(skeleton)]
    calls, errors = {}, []
    for m in REGISTRATION.finditer(skeleton):
        arg = m.group(1).strip()
        where = f"{path}:{skeleton.count(chr(10), 0, m.start()) + 1}"
        nr = NR.fullmatch(arg)
        if nr:
            calls.setdefault(nr.group(1).lower(), where)
            continue
        if IDENT.fullmatch(arg):
            around = [lp for lp in loops if lp[0] == arg and lp[2] < m.start() <= lp[3]]
            if around:
                elements = [e.strip() for e in max(around, key=lambda lp: lp[2])[1].split(",") if e.strip()]
                for element in elements:
                    nr = NR.fullmatch(element)
                    if nr:
                        calls.setdefault(nr.group(1).lower(), where)
                    else:
                        errors.append(f"{where}: the loop over {arg} names {element}, which this check reads as no call")
                continue
        if arg.startswith(("ctx", "self", "Refusal")) or "::" in arg:
            continue
        errors.append(f"{where}: a registration of the table names {arg}, which this check reads as no call")
    return calls, errors


def table(root):
    """Every call that the sentry's table registers, and the errors of reading it."""
    calls, errors = {}, []
    top = os.path.join(root, TABLE_DIR)
    for base, dirs, files in os.walk(top):
        dirs[:] = sorted(d for d in dirs if d != "testhost")
        for name in sorted(files):
            if not name.endswith(".rs") or name.endswith(".test.rs"):
                continue
            path = os.path.join(base, name)
            with open(path, encoding="utf-8") as f:
                text = f.read()
            if ".handle(" not in text and ".refuse(" not in text:
                continue
            found, bad = registered(text, os.path.relpath(path, root))
            for call, where in found.items():
                calls.setdefault(call, where)
            errors += bad
    if not calls:
        errors.append(f"{TABLE_DIR}: the sentry's table registers no call")
    return {c: w for c, w in calls.items() if c not in NOT_CALLS}, errors


def made(root):
    """Every call that the matrix makes: the call of each row, and the calls of the scenarios."""
    path = os.path.join(root, PROBE)
    if not os.path.isfile(path):
        return {}, [f"{PROBE}: no such file"]
    with open(path, encoding="utf-8") as f:
        code = strip_comments(f.read(), rust=False)
    calls, errors = {}, []
    for m in ROW.finditer(code):
        calls.setdefault(m.group(1), f"{PROBE}:{code.count(chr(10), 0, m.start()) + 1}")
    if not calls:
        errors.append(f"{PROBE}: no OP, XOP or BOP row names a call")
    scenario = SCENARIO.search(code)
    if not scenario:
        errors.append(f"{PROBE}: the probe lists no SCENARIO_CALLS")
    else:
        for call in scenario.group(1).split():
            if CALL_NAME.fullmatch(call):
                calls.setdefault(call, f"{PROBE}: SCENARIO_CALLS")
            else:
                errors.append(f"{PROBE}: SCENARIO_CALLS names {call}, which this check reads as no call")
    return calls, errors


def exempt(root):
    """Every exempt call with its reason, and the errors of the list."""
    path = os.path.join(root, EXEMPT)
    if not os.path.isfile(path):
        return {}, [f"{EXEMPT}: no such file"]
    reasons, calls, seen, errors, listing = set(), {}, set(), [], False
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    for number, line in enumerate(lines, 1):
        where = f"{EXEMPT}:{number}"
        if line.startswith("#"):
            if REASONS.match(line):
                listing = True
            elif listing and REASON.match(line):
                reasons.add(REASON.match(line).group(1))
            continue
        if not line.strip():
            continue
        fields = line.split("\t")
        if len(fields) != 2 or not all(x and x == x.strip() for x in fields):
            errors.append(f"{where}: an exemption is one call and one reason, separated by a tab")
            continue
        call, reason = fields
        if call in seen:
            errors.append(f"{where}: {call} is exempt twice")
        seen.add(call)
        if reason not in reasons:
            errors.append(f"{where}: the reason {reason} of {call} is not among the reasons of the header")
        else:
            calls.setdefault(call, reason)
    return calls, errors


def check(root):
    """The errors of the matrix against the table, and the counts of the success line."""
    all_calls, errors = table(root)
    made_calls, bad = made(root)
    errors += bad
    exempt_calls, bad = exempt(root)
    errors += bad
    for call in sorted(all_calls):
        if call not in made_calls and call not in exempt_calls:
            errors.append(f"{all_calls[call]}: the call {call} is neither made by the matrix nor exempt")
    for call in sorted(made_calls.keys() & exempt_calls.keys()):
        errors.append(f"{EXEMPT}: the call {call} is made by the matrix ({made_calls[call]}) and exempt")
    for call in sorted(exempt_calls.keys() - all_calls.keys()):
        errors.append(f"{EXEMPT}: the exempt call {call} is no call of the sentry's table")
    for call in sorted(made_calls.keys() - all_calls.keys()):
        errors.append(f"{made_calls[call]}: the matrix makes {call}, which is no call of the sentry's table")
    return errors, len(made_calls.keys() & all_calls.keys()), len(all_calls)


def main(argv):
    if len(argv) > 2 or (len(argv) == 2 and argv[1].startswith("-")):
        print("usage: check-sentry-view-matrix.py [REPO_ROOT]", file=sys.stderr)
        return 2
    root = argv[1] if len(argv) == 2 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    errors, made_count, all_count = check(root)
    if errors:
        for error in errors:
            print(f"check-sentry-view-matrix: {error}", file=sys.stderr)
        return 1
    print(f"the matrix makes {made_count} of the sentry's {all_count} calls; the rest are exempt")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

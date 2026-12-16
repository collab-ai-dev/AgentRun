#!/usr/bin/env python3
"""Validates a Prometheus text exposition (format 0.0.4), as AgentRun's processes write it.

usage: validate-exposition.py [--prefix P] [--family NAME]... [--sorted] [FILE|-] [NAME...]

Reads FILE (standard input for `-` or none) and checks, line by line:
  - every line is a `# HELP`, a `# TYPE`, another comment, or a sample; no blank line inside;
  - a family is declared once: its HELP, then its TYPE (counter, gauge, histogram, summary or
    untyped), before any of its samples, and its samples follow it without another family's
    between them;
  - a name is `[a-zA-Z_:][a-zA-Z0-9_:]*` and starts with the prefix (`agentrun_` unless --prefix
    says otherwise; an empty --prefix accepts any);
  - a label is `[a-zA-Z_][a-zA-Z0-9_]*`, not `__`-prefixed and not repeated in one series, and
    its value escapes only backslash, double quote and line feed;
  - a value is a float, `NaN`, `+Inf` or `-Inf`, and an optional timestamp is an integer;
  - a counter's samples are finite and not negative;
  - a histogram's series each have `_bucket` lines whose `le` rises to a last `+Inf`, with counts
    that never fall, then `_sum`, and a `_count` equal to the `+Inf` bucket;
  - a summary's quantiles lie in [0, 1], with `_sum` and `_count` beside them;
  - no series appears twice; with --sorted, families come in the order of their names.
Every NAME given (positional after the file, or by --family) must be declared.

Prints `ok: <n> families, <m> samples` or one problem a line (`line N: ...`), and exits 0 when the
text is valid, 1 when it is not, 2 on a usage error or a file that cannot be read.
"""

import argparse
import math
import re
import sys

NAME = re.compile(r"[a-zA-Z_:][a-zA-Z0-9_:]*")
LABEL = re.compile(r"[a-zA-Z_][a-zA-Z0-9_]*")
KINDS = ("counter", "gauge", "histogram", "summary", "untyped")
SUFFIXES = {"histogram": ("_bucket", "_sum", "_count"), "summary": ("_sum", "_count")}


def parse_value(text):
    if text in ("+Inf", "Inf"):
        return math.inf
    if text == "-Inf":
        return -math.inf
    if text == "NaN":
        return math.nan
    if not re.fullmatch(r"[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?", text):
        raise ValueError(text)
    return float(text)


def parse_labels(text, at):
    """`{a="x",b="y"}` from position `at`; answers (labels as a list of pairs, next position)."""
    labels = []
    i = at + 1
    while True:
        if i < len(text) and text[i] == "}":
            return labels, i + 1
        m = LABEL.match(text, i)
        if not m:
            raise ValueError(f"a label name is expected at column {i + 1}")
        name = m.group(0)
        i = m.end()
        if text[i : i + 2] != '="':
            raise ValueError(f"label {name} has no quoted value")
        i += 2
        value = []
        while True:
            if i >= len(text):
                raise ValueError(f"label {name}'s value is not closed")
            c = text[i]
            if c == "\\":
                nxt = text[i + 1 : i + 2]
                if nxt not in ("\\", '"', "n"):
                    raise ValueError(f"label {name}'s value escapes {nxt!r}")
                value.append({"n": "\n"}.get(nxt, nxt))
                i += 2
            elif c == '"':
                i += 1
                break
            else:
                value.append(c)
                i += 1
        labels.append((name, "".join(value)))
        if text[i : i + 1] == ",":
            i += 1
        elif text[i : i + 1] != "}":
            raise ValueError(f"a comma or a closing brace is expected after label {name}")


class Family:
    def __init__(self, name, line):
        self.name, self.line, self.kind, self.help = name, line, None, False
        self.series = {}  # histogram and summary: the series' labels without le/quantile -> parts


def family_of(sample, families, current):
    """The family a sample name belongs to: its own name, or a histogram's or summary's part."""
    if current is not None:
        if sample == current.name:
            return current, ""
        for suffix in SUFFIXES.get(current.kind, ()):
            if sample == current.name + suffix:
                return current, suffix
    for family in families.values():
        if sample == family.name:
            return family, ""
        for suffix in SUFFIXES.get(family.kind, ()):
            if sample == family.name + suffix:
                return family, suffix
    return None, ""


def validate(text, prefix, required, ordered):
    problems = []
    families = {}
    order = []
    current = None
    seen = set()
    samples = 0
    lines = text.split("\n")
    if text and not text.endswith("\n"):
        problems.append(f"line {len(lines)}: the text does not end in a line feed")
    if text.endswith("\n"):
        lines = lines[:-1]
    for number, line in enumerate(lines, 1):
        where = f"line {number}"
        if not line.strip():
            problems.append(f"{where}: a blank line")
            continue
        if line.startswith("#"):
            parts = line.split(" ", 3)
            if len(parts) >= 3 and parts[1] in ("HELP", "TYPE"):
                name = parts[2]
                if not NAME.fullmatch(name):
                    problems.append(f"{where}: {name!r} is not a metric name")
                    continue
                if prefix and not name.startswith(prefix):
                    problems.append(f"{where}: {name} does not start with {prefix}")
                family = families.get(name)
                if parts[1] == "HELP":
                    if family is not None:
                        problems.append(f"{where}: {name} is declared again (first at line {family.line})")
                        continue
                    help_text = parts[3] if len(parts) > 3 else ""
                    if re.search(r"\\[^\\n]", help_text.replace("\\\\", "")):
                        problems.append(f"{where}: {name}'s help escapes something other than \\\\ and \\n")
                    family = Family(name, number)
                    family.help = True
                    families[name] = family
                    order.append(name)
                    current = family
                else:
                    kind = parts[3].strip() if len(parts) > 3 else ""
                    if kind not in KINDS:
                        problems.append(f"{where}: {name} has the type {kind!r}")
                    if family is None:
                        problems.append(f"{where}: {name}'s TYPE comes before its HELP")
                        family = Family(name, number)
                        families[name] = family
                        order.append(name)
                    elif family.kind is not None:
                        problems.append(f"{where}: {name} is typed twice")
                    elif family is not current:
                        problems.append(f"{where}: {name}'s TYPE is not beside its HELP")
                    family.kind = kind
                    current = family
            continue
        m = NAME.match(line)
        if not m:
            problems.append(f"{where}: not a sample: {line[:80]!r}")
            continue
        sample = m.group(0)
        rest = line[m.end() :]
        labels = []
        try:
            if rest.startswith("{"):
                labels, end = parse_labels(line, m.end())
                rest = line[end:]
        except ValueError as error:
            problems.append(f"{where}: {error}")
            continue
        names = [n for n, _ in labels]
        if len(set(names)) != len(names):
            problems.append(f"{where}: {sample} repeats a label")
        if any(n.startswith("__") for n in names):
            problems.append(f"{where}: {sample} has a reserved label name")
        fields = rest.split()
        if not rest.startswith(" ") or len(fields) not in (1, 2):
            problems.append(f"{where}: {sample} has no single value")
            continue
        try:
            value = parse_value(fields[0])
        except ValueError:
            problems.append(f"{where}: {sample}'s value {fields[0]!r} is not a number")
            continue
        if len(fields) == 2 and not re.fullmatch(r"-?\d+", fields[1]):
            problems.append(f"{where}: {sample}'s timestamp {fields[1]!r} is not an integer")
        samples += 1
        family, suffix = family_of(sample, families, current)
        if family is None or family.kind is None:
            problems.append(f"{where}: {sample} has no HELP and TYPE before it")
            continue
        if family is not current:
            problems.append(f"{where}: {sample} is apart from its family {family.name} (another family is between)")
        key = (sample, tuple(sorted(labels)))
        if key in seen:
            problems.append(f"{where}: {sample}{dict(labels)} appears twice")
        seen.add(key)
        if family.kind == "counter" and (math.isnan(value) or value < 0 or math.isinf(value)):
            problems.append(f"{where}: counter {sample} is {fields[0]}")
        if family.kind in SUFFIXES:
            own = tuple(sorted((n, v) for n, v in labels if n not in ("le", "quantile")))
            parts = family.series.setdefault(own, {"buckets": [], "sum": None, "count": None, "line": number})
            if suffix == "_bucket":
                le = dict(labels).get("le")
                if le is None:
                    problems.append(f"{where}: {sample} has no le label")
                    continue
                try:
                    parts["buckets"].append((parse_value(le), value, number))
                except ValueError:
                    problems.append(f"{where}: {sample}'s le {le!r} is not a number")
            elif suffix == "_sum":
                parts["sum"] = value
            elif suffix == "_count":
                parts["count"] = value
            elif family.kind == "summary":
                quantile = dict(labels).get("quantile")
                try:
                    if quantile is None or not 0 <= parse_value(quantile) <= 1:
                        raise ValueError
                except ValueError:
                    problems.append(f"{where}: {sample}'s quantile {quantile!r} is not in [0, 1]")
            else:
                problems.append(f"{where}: histogram {family.name} has a bare sample {sample}")
    for name in order:
        family = families[name]
        if family.kind is None:
            problems.append(f"line {family.line}: {name} has a HELP and no TYPE")
        for own, parts in family.series.items():
            series = f"line {parts['line']}: {name}{dict(own)}"
            if parts["sum"] is None or parts["count"] is None:
                problems.append(f"{series} lacks its _sum or its _count")
            if family.kind != "histogram":
                continue
            buckets = parts["buckets"]
            if not buckets or not math.isinf(buckets[-1][0]):
                problems.append(f"{series}: its last bucket is not le=\"+Inf\"")
                continue
            for (le_a, n_a, _), (le_b, n_b, at) in zip(buckets, buckets[1:]):
                if not le_b > le_a:
                    problems.append(f"line {at}: {name}'s le does not rise ({le_a} then {le_b})")
                if n_b < n_a:
                    problems.append(f"line {at}: {name}'s bucket counts fall ({n_a} then {n_b})")
            if parts["count"] is not None and parts["count"] != buckets[-1][1]:
                problems.append(f"{series}: _count {parts['count']} is not the +Inf bucket's {buckets[-1][1]}")
    if ordered and order != sorted(order):
        problems.append("the families are not in the order of their names")
    for name in required:
        if name not in families:
            problems.append(f"the family {name} is not declared")
    return problems, len(families), samples


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("file", nargs="?", default="-")
    parser.add_argument("names", nargs="*", help="families that must be declared")
    parser.add_argument("--family", action="append", default=[], help="a family that must be declared")
    parser.add_argument("--prefix", default="agentrun_", help="every name's prefix (empty for any)")
    parser.add_argument("--sorted", action="store_true", help="families must come in name order")
    args = parser.parse_args()
    try:
        if args.file == "-":
            text = sys.stdin.read()
        else:
            with open(args.file, encoding="utf-8") as handle:
                text = handle.read()
    except (OSError, UnicodeDecodeError) as error:
        print(f"validate-exposition: {error}", file=sys.stderr)
        return 2
    problems, families, samples = validate(text, args.prefix, args.names + args.family, args.sorted)
    if problems:
        for problem in problems[:200]:
            print(problem)
        if len(problems) > 200:
            print(f"... and {len(problems) - 200} more")
        return 1
    print(f"ok: {families} families, {samples} samples")
    return 0


if __name__ == "__main__":
    sys.exit(main())

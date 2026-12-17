#!/usr/bin/env python3
"""Merge the lock-order logs of every sentry process of one or more runs into one graph.

Usage:
    sentry-lock-order.py [--edges] LOG_OR_REPORT_DIR...

A directory means <dir>/res/lock-order.log. A sentry built with the feature lock-order appends
its lines to the file that AGENTRUN_SENTRY_LOCK_ORDER_LOG names; the two test runners set that to
/res/lock-order.log when given --lock-order. The lines are tab-separated:

    edge     <held class> <taken class> <where the held lock was taken> <where the second was>
    retaken  <class> <where it was held> <where it was taken again>

Any other line is passed over. An order is kept once, with the first sites seen. The reader
prints `orders N between M classes of locks, from L lines` (with --edges, each order as
`A -> B<TAB>held / taken`), one shortest cycle through each class that lies on one, each lock that
a thread took while it held it, then LOCK ORDER PASSES or LOCK ORDER FAILS. A cycle whose every
class belongs to the record's own unit tests is made on purpose and does not count.

Exit status: 0 passes, 1 a cycle or a re-taken lock (or bad usage), 2 no line was read.
Standard library only.
"""

import os
import re
import sys

TEST_CLASSES = "lockorder::tests::"


def short(name):
    name = name.replace("agentrun_sentry_kernel::", "")
    return re.sub(r"\b(?:core|alloc|std)::(?:[a-z_0-9]+::)+", "", name)


def place(text):
    return re.sub(r"^.*?crates/sentry/", "", text)


def cycles(edges):
    after = {}
    for a, b in edges:
        after.setdefault(a, set()).add(b)
        after.setdefault(b, set())

    def path(start, goal):
        seen, queue = {start: None}, [start]
        for node in queue:
            for nxt in sorted(after[node]):
                if nxt == goal:
                    out = [node]
                    while seen[out[-1]] is not None:
                        out.append(seen[out[-1]])
                    return out[::-1]
                if nxt not in seen:
                    seen[nxt] = node
                    queue.append(nxt)
        return None

    found = {}
    for node in sorted(after):
        loop = path(node, node)
        if loop:
            least = loop.index(min(loop))
            found.setdefault(tuple(loop[least:] + loop[:least]), None)
    return list(found)


def read_logs(paths):
    """({(held, taken): (held_at, taken_at)}, {class: (held_at, taken_at)}, lines read)."""
    edges, retaken, lines = {}, {}, 0
    for path in paths:
        if os.path.isdir(path):
            path = os.path.join(path, "res", "lock-order.log")
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                lines += 1
                fields = line.rstrip("\n").split("\t")
                if fields[0] == "edge" and len(fields) == 5:
                    edges.setdefault((short(fields[1]), short(fields[2])), (place(fields[3]), place(fields[4])))
                elif fields[0] == "retaken" and len(fields) == 4:
                    retaken.setdefault(short(fields[1]), (place(fields[2]), place(fields[3])))
    return edges, retaken, lines


def main(argv):
    listing = False
    paths = []
    for arg in argv:
        if arg == "--edges":
            listing = True
        elif arg.startswith("-"):
            sys.exit(__doc__.strip())
        else:
            paths.append(arg)
    if not paths:
        sys.exit(__doc__.strip())
    try:
        edges, retaken, lines = read_logs(paths)
    except OSError as error:
        sys.exit(f"sentry-lock-order: {error}")
    if lines == 0:
        print("sentry-lock-order: no order was read: was the sentry built with the feature lock-order?")
        return 2
    classes = {c for edge in edges for c in edge}
    print(f"orders {len(edges)} between {len(classes)} classes of locks, from {lines} lines")
    if listing:
        for (a, b), (held, taken) in sorted(edges.items()):
            print(f"{a} -> {b}\t{held} / {taken}")
    failed = False
    for loop in cycles(edges):
        if all(TEST_CLASSES in c for c in loop):
            continue
        failed = True
        print(f"CYCLE of {len(loop)} locks:")
        for i, a in enumerate(loop):
            b = loop[(i + 1) % len(loop)]
            held, taken = edges[(a, b)]
            print(f"  {a}\n    held at {held}\n  then {b}\n    taken at {taken}")
    for name, (held, taken) in sorted(retaken.items()):
        failed = True
        print(f"RETAKEN: a thread took a lock that it held:\n  {name}\n    held at {held}\n    taken again at {taken}")
    print("LOCK ORDER FAILS" if failed else "LOCK ORDER PASSES")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

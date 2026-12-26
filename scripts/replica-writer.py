#!/usr/bin/env python3
"""The guest writer of the replica drill, and the check of what a recovered guest still holds.

    replica-writer.py write --dir DIR --memory DIR [--pause SECONDS] [--limit N]
    replica-writer.py last  --dir DIR
    replica-writer.py check --dir DIR --memory DIR [--samples FILE]
    replica-writer.py judge --report FILE --first N --floor N

`write` writes one block after another until it is stopped: 4 KiB to a file on the guest's disk, the
same 4 KiB to a file in its memory (a tmpfs), then a line to a journal, each synced before the next.
The files are rings of 4,096 blocks, so after the first turn every block is one written over.

A line of the journal is `<n> <clock> <digest>`. The digest is of the line before it, n and a
nanosecond clock, and it fills the block. So two runs that part after line n have no equal line after
it, although both count on: a line that `last` answered before the host was lost, and that a recovered
guest's journal holds, was held by the replica. Numbers alone would not say so, for the guest writes on
as soon as it is back.

`check` wants the writer stopped. It reads the disk's file past the page cache: the cache came back
with the guest's memory and would answer for a disk that lost a block. It prints one JSON object and
ends with 0 when every block and line is right, else 1. `held` is the highest sample that the journal
holds, and `lost` the lowest that it does not.

`judge` turns that object into PASS and FAIL lines, on the host. `--first` is a sample taken after the
first replica round was committed, so the full copy holds nothing above it: a guest that came back with
no more than that shows that no later round carried its data. `--floor` is a sample taken before the last
round was captured, which bounds what may be lost.
"""

import argparse
import hashlib
import json
import os
import sys
import time

BLOCK = 4096
RING = 4096
JOURNAL = "journal"
FILE = "blocks"
START = "0" * 32


def digest(before, n, clock):
    return hashlib.sha256(f"{before} {n} {clock}".encode()).hexdigest()[:32]


def block(text):
    return (text * (BLOCK // len(text))).encode()


def read_journal(directory):
    """The journal's lines as (n, clock, digest). A last line with no newline was never finished."""
    try:
        with open(os.path.join(directory, JOURNAL), "rb") as handle:
            data = handle.read()
    except FileNotFoundError:
        return []
    lines = data.split(b"\n")[:-1]
    answer = []
    for line in lines:
        parts = line.split(b" ")
        try:
            answer.append((int(parts[0]), int(parts[1]), parts[2].decode("ascii")))
        except (IndexError, ValueError):
            answer.append((-1, 0, ""))
    return answer


def ring(path):
    handle = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
    if os.fstat(handle).st_size != RING * BLOCK:
        os.ftruncate(handle, RING * BLOCK)
    return handle


def write(args):
    os.makedirs(args.dir, exist_ok=True)
    os.makedirs(args.memory, exist_ok=True)
    held = read_journal(args.dir)
    n, before = (held[-1][0] + 1, held[-1][2]) if held else (0, START)
    disk, memory = ring(os.path.join(args.dir, FILE)), ring(os.path.join(args.memory, FILE))
    journal = os.open(os.path.join(args.dir, JOURNAL), os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    end = None if args.limit is None else n + args.limit
    while end is None or n < end:
        clock = time.time_ns()
        text = digest(before, n, clock)
        data = block(text)
        for handle in (disk, memory):
            os.pwrite(handle, data, (n % RING) * BLOCK)
            os.fsync(handle)
        os.write(journal, f"{n} {clock} {text}\n".encode())
        os.fsync(journal)
        n, before = n + 1, text
        time.sleep(args.pause)
    return 0


def last(args):
    try:
        with open(os.path.join(args.dir, JOURNAL), "rb") as handle:
            handle.seek(max(0, os.fstat(handle.fileno()).st_size - 4096))
            whole = handle.read().split(b"\n")[:-1]
    except FileNotFoundError:
        return 1
    if not whole:
        return 1
    n, _, text = whole[-1].decode("ascii").split(" ")
    print(n, text)
    return 0


def drop_cache(path):
    """Whether the next read of `path` comes from the disk."""
    handle = os.open(path, os.O_RDONLY)
    try:
        os.fsync(handle)
    finally:
        os.close(handle)
    try:
        with open("/proc/sys/vm/drop_caches", "w") as drop:
            drop.write("3\n")
    except OSError:
        return False
    return True


def wrong_blocks(path, held, first):
    """The numbers of the blocks from `first` on that `path` does not hold as they were written."""
    wrong = []
    with open(path, "rb") as handle:
        for n, _, text in held:
            if n < first:
                continue
            handle.seek((n % RING) * BLOCK)
            if handle.read(BLOCK) != block(text):
                wrong.append(n)
    return wrong


def check(args):
    cold = drop_cache(os.path.join(args.dir, FILE))
    held = read_journal(args.dir)
    broken_line, before = None, START
    for at, (n, clock, text) in enumerate(held):
        if n != at or text != digest(before, n, clock):
            broken_line = at
            break
        before = text
    report = {"cold": cold, "journal_broken_at": broken_line, "last": len(held) - 1}
    if not held or broken_line is not None:
        report.update(first_checked=None, checked=0, wrong_file=[], wrong_memory=[])
    else:
        # The writer was stopped somewhere in the block after the last line, over the ring's oldest.
        first = max(0, len(held) - RING + 1)
        report.update(
            first_checked=first,
            checked=len(held) - first,
            wrong_file=wrong_blocks(os.path.join(args.dir, FILE), held, first),
            wrong_memory=wrong_blocks(os.path.join(args.memory, FILE), held, first),
        )
    lines = {(n, text) for n, _, text in held}
    samples = {}
    if args.samples:
        with open(args.samples) as handle:
            for line in handle:
                label, n, text = line.split()
                samples.setdefault(label, []).append((int(n), text))
    seen = sorted({sample for of in samples.values() for sample in of})
    report["held"] = max((n for n, text in seen if (n, text) in lines), default=None)
    report["lost"] = min((n for n, text in seen if (n, text) not in lines), default=None)
    print(json.dumps(report, sort_keys=True))
    whole = held and broken_line is None and not report["wrong_file"] and not report["wrong_memory"]
    return 0 if whole else 1


def named(numbers):
    """The first few of a list of block numbers, and how many there are."""
    more = f" and {len(numbers) - 8} more" if len(numbers) > 8 else ""
    return ", ".join(str(n) for n in numbers[:8]) + more


def judge(args):
    try:
        with open(args.report) as handle:
            report = json.load(handle)
        last_line, held, lost = report["last"], report["held"], report["lost"]
        first_checked, checked = report["first_checked"], report["checked"]
        broken, cold = report["journal_broken_at"], report["cold"]
        wrong = {"on its disk": report["wrong_file"], "in its memory": report["wrong_memory"]}
    except (OSError, ValueError, KeyError, TypeError):
        print("FAIL the recovered guest gave no report of its blocks")
        return 1
    lines = []

    def verdict(right, text, otherwise):
        lines.append(f"PASS {text}" if right else f"FAIL {otherwise}")

    verdict(broken is None, f"the recovered journal is whole ({last_line + 1} lines)", f"the recovered journal is broken at line {broken}")
    verdict(cold, "the disk's blocks were read from the disk", "the disk's blocks were read from the guest's memory: they say nothing of its disk")
    for place, numbers in wrong.items():
        verdict(
            checked > 0 and not numbers,
            f"all {checked} blocks {place} are as they were written",
            f"{len(numbers)} of {checked} blocks {place} are wrong: {named(numbers)}" if checked else f"no block {place} was checked",
        )
    above = held is not None and held > args.first
    verdict(
        above,
        f"a delta round carried the guest's writes (block {held}, above the first copy's {args.first})",
        f"no delta round was exercised: the guest came back at block {held}, the first copy's last is {args.first}",
    )
    verdict(
        held is not None and held >= args.floor,
        f"the last round's writes came back (block {held}, at least {args.floor})",
        f"the guest lost more than its last round: it came back at block {held}, and {args.floor} was written before that round",
    )
    if above and first_checked is not None:
        # The writer goes on in the recovered guest and may have written over all that came back.
        carried = held - max(first_checked, args.first + 1) + 1
        verdict(carried > 0, f"{carried} of the checked blocks came back by a delta round", "no checked block came back by a delta round: the guest wrote over them all")
    print("\n".join(lines))
    print(f"NOTE last block {last_line}; came back with at least {held}; first lost sample {lost}; the first copy's {args.first}; before the last round {args.floor}; checked {checked}")
    return 1 if any(line.startswith("FAIL ") for line in lines) else 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name, run in (("write", write), ("last", last), ("check", check)):
        command = commands.add_parser(name)
        command.set_defaults(run=run)
        command.add_argument("--dir", required=True)
        if name in ("write", "check"):
            command.add_argument("--memory", required=True)
        if name == "write":
            command.add_argument("--pause", type=float, default=0.02)
            command.add_argument("--limit", type=int)
        if name == "check":
            command.add_argument("--samples")
    command = commands.add_parser("judge")
    command.set_defaults(run=judge)
    command.add_argument("--report", required=True)
    command.add_argument("--first", type=int, required=True)
    command.add_argument("--floor", type=int, required=True)
    args = parser.parse_args(argv)
    return args.run(args)


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env python3
"""Reduces a run's scrapes of the remote process to one row of counter deltas per cell and node.

Usage:
    python3 -I scripts/fetch-counters.py <metrics dir>

Pairs each `<cell>.<node>.before.prom` with its `<cell>.<node>.after.prom` and prints one
tab-separated row per pair: the cell, the node, then each column's growth from the first scrape
to the second. A counter the build does not publish is `-`. The columns keep a fixed order, so
the reports of two builds line up even where one build has series the other lacks.

Each read engine family carries `kind` (`memory`, `rootfs`, `fill`): its column is the sum of
the kinds, and `fetched_{memory,rootfs,fill}_mib` split the fetched bytes by kind.

Standard library only.
"""

import os
import re
import sys

MIB = 1 << 20
KINDS = ("memory", "rootfs", "fill")

# (column, family, divisor): each column sums every series of its family.
COLUMNS = (
    ("fetched_mib", "agentrun_remote_fetched_bytes_total", MIB),
    ("faulted_mib", "agentrun_remote_read_faulted_bytes_total", MIB),
    ("local_reads", "agentrun_remote_local_reads_total", 1),
    ("cache_hit_chunks", "agentrun_remote_cache_hit_chunks_total", 1),
    ("cache_miss_chunks", "agentrun_remote_cache_miss_chunks_total", 1),
    ("cache_corrupt_chunks", "agentrun_remote_cache_corrupt_chunks_total", 1),
    ("cache_read_errors", "agentrun_remote_cache_read_errors_total", 1),
    ("cache_write_failures", "agentrun_remote_cache_write_failures_total", 1),
    ("flights", "agentrun_remote_flights_total", 1),
    ("single_flight_waits", "agentrun_remote_single_flight_waits_total", 1),
    ("source_attempts", "agentrun_remote_source_attempts_total", 1),
    ("source_retries", "agentrun_remote_source_retries_total", 1),
    ("source_failures", "agentrun_remote_source_failures_total", 1),
    ("hedges", "agentrun_remote_hedges_total", 1),
    ("readaheads", "agentrun_remote_readaheads_total", 1),
    ("withdrawals", "agentrun_remote_withdrawals_total", 1),
    ("startup_floor_holds", "agentrun_remote_scheduler_startup_floor_holds_total", 1),
    ("ublk_reads", "agentrun_remote_ublk_reads_total", 1),
    ("decoded_idle_released_blocks", "agentrun_remote_decoded_cache_idle_released_blocks_total", 1),
)

SAMPLE = re.compile(r'^([a-zA-Z_:][a-zA-Z0-9_:]*)(\{[^}]*\})?\s+(\S+)')
LABEL = re.compile(r'(\w+)="((?:[^"\\]|\\.)*)"')


def scrape(path):
    """The samples of one scrape: {family: {labels: value}}, labels a sorted tuple of pairs."""
    families = {}
    with open(path, encoding="utf-8") as text:
        for line in text:
            if not line.strip() or line.startswith("#"):
                continue
            sample = SAMPLE.match(line)
            if not sample:
                continue
            name, labels, value = sample.groups()
            try:
                number = float(value)
            except ValueError:
                continue
            pairs = tuple(sorted(LABEL.findall(labels or "")))
            families.setdefault(name, {})[pairs] = number
    return families


def total(families, family, kind=None):
    """The sum of `family`'s series (of `kind` alone where named); None where it is absent."""
    series = families.get(family)
    if series is None:
        return None
    return sum(
        value
        for labels, value in series.items()
        if kind is None or ("kind", kind) in labels
    )


def delta(before, after, family, divisor, kind=None):
    first, last = total(before, family, kind), total(after, family, kind)
    if first is None or last is None:
        return "-"
    grown = (last - first) / divisor
    return f"{grown:.1f}" if divisor != 1 else f"{grown:.0f}"


def main(argv):
    if len(argv) != 2 or not os.path.isdir(argv[1]):
        sys.stderr.write("usage: fetch-counters.py <metrics dir>\n")
        return 2
    directory = argv[1]
    pairs = sorted(
        name[: -len(".before.prom")]
        for name in os.listdir(directory)
        if name.endswith(".before.prom")
        and os.path.exists(os.path.join(directory, name[: -len(".before.prom")] + ".after.prom"))
    )
    header = ["cell", "node"] + [column for column, _, _ in COLUMNS]
    header += [f"fetched_{kind}_mib" for kind in KINDS]
    print("\t".join(header))
    for pair in pairs:
        cell, _, node = pair.rpartition(".")
        before = scrape(os.path.join(directory, pair + ".before.prom"))
        after = scrape(os.path.join(directory, pair + ".after.prom"))
        row = [cell or pair, node if cell else "-"]
        row += [delta(before, after, family, divisor) for _, family, divisor in COLUMNS]
        row += [
            delta(before, after, "agentrun_remote_fetched_bytes_total", MIB, kind)
            for kind in KINDS
        ]
        print("\t".join(row))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

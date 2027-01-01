#!/usr/bin/env python3
"""Print what a node's read engine and peer serving did between two scrapes of its metrics.

Usage:
    python3 -I scripts/fetch-counters.py <metrics dir>

The directory holds <cell>.<node>.before.prom and <cell>.<node>.after.prom, two scrapes of the
node's remote process's own /metrics endpoint. One tab-separated row per pair goes to standard
output: the node, the cell, then each column's growth from the first scrape to the second. A
counter the build does not publish is "-".

The first columns keep the order every fetch report has, so two builds' reports line up: each
reads the remote process's series of the same meaning, and a column with none is "-". The columns
after them are the remote process's own read and scheduler counters.

Each read engine family carries `kind` (`memory`, `rootfs`, `fill`): its column is the sum of
the kinds, and `fetched_{memory,rootfs,fill}_mib` split the fetched bytes by kind. The
scheduler's starts carry `class`: `scheduler_started_{demand,startup,fill,publish}` split them.

Standard library only.
"""

import os
import re
import sys

MIB = 1 << 20
KINDS = ("memory", "rootfs", "fill")
CLASSES = ("demand", "startup", "fill", "publish")
PREFIX = "agentrun_remote_"

# The fixed counts: (column, the remote process's family without its prefix, or None where it
# has none of that meaning).
COUNTS = (
    ("flights", "flights_total"), ("starts", "source_attempts_total"),
    ("flights_ordered", None), ("flights_race", None), ("flights_prefetch", None),
    ("flights_fill", None), ("speculative_starts", None), ("speculative_skips", None),
    ("skips_unavailable", None), ("skips_policy", None), ("skips_disposal", None),
    ("skips_admission", None), ("primary_wins", None), ("secondary_wins", None),
    ("primary_failures", None), ("secondary_failures", None), ("secondary_cut", None),
    ("recoveries", None), ("exhausted", None), ("hedges", "hedges_total"),
    ("hedge_wins", "hedges_won_total"), ("body_hedges", None), ("readaheads", "readaheads_total"),
    ("stream_continuations", None), ("stream_doublings", None),
    ("body_stall_give_ups", None), ("body_stall_waits", None),
    ("peer_probe_held", "peer_probe_held"), ("peer_probe_refused", "peer_probe_refused"),
    ("peer_probe_timeouts", "peer_probe_timeouts"),
    ("peer_serve_requests", "peer_serve_requests"), ("peer_serve_busy", "peer_serve_busy"),
    ("peer_serve_busy_background", "peer_serve_busy_background"),
    ("peer_serve_stalled", "peer_serve_stalled"),
    ("peer_serve_unauthorized", "peer_serve_unauthorized"),
    ("peer_serve_not_held", "peer_serve_not_held"),
    ("peer_serve_read_failures", "peer_serve_read_failures"),
)
# The fixed byte counts, shown in MiB under the column's name with _mib for _bytes.
BYTES = (
    ("object_storage_received_bytes", None), ("peer_received_bytes", "peer_fetched_bytes_total"),
    ("sparse_received_bytes", None), ("primary_received_bytes", None),
    ("secondary_received_bytes", None), ("primary_selected_bytes", None),
    ("secondary_selected_bytes", None), ("discarded_bytes", "discarded_bytes_total"), ("readahead_bytes", None),
    ("peer_serve_bytes", "peer_serve_bytes"),
)
# The mean time to a request's first byte, by the `source` of the histogram that times it.
FIRST_BYTE_FAMILY = "source_first_byte_seconds"
FIRST_BYTE = (("object_first_byte_ms", "origin"), ("peer_first_byte_ms", "peer"))
# The remote process's own counts: (column, family, label or None).
OWN = tuple(
    (name, name + "_total", None)
    for name in (
        "local_reads", "cache_hit_chunks", "cache_miss_chunks", "cache_corrupt_chunks",
        "cache_read_errors", "cache_write_failures", "cache_writes_skipped",
        "single_flight_waits", "source_retries", "source_failures", "withdrawals",
        "peer_outrun",
    )
) + tuple(
    (f"scheduler_started_{name}", "scheduler_started_total", ("class", name)) for name in CLASSES
) + (
    ("scheduler_promoted", "scheduler_promoted_total", None),
    ("scheduler_queued", "scheduler_queued_total", None),
    ("startup_floor_holds", "scheduler_startup_floor_holds_total", None),
    ("ublk_reads", "ublk_reads_total", None),
    ("decoded_idle_released_blocks", "decoded_cache_idle_released_blocks_total", None),
)
OWN_MIB = (
    ("read_faulted_mib", "read_faulted_bytes_total", None),
    ("fetched_mib", "fetched_bytes_total", None),
) + tuple((f"fetched_{kind}_mib", "fetched_bytes_total", ("kind", kind)) for kind in KINDS)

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


def total(families, family, label=None):
    """The sum of `family`'s series (of those with `label`, a (name, value) pair, alone where
    named); None where it is absent."""
    series = families.get(family)
    if series is None:
        return None
    return sum(
        value
        for labels, value in series.items()
        if label is None or label in labels
    )


def named(families, family):
    """The family's full name in a scrape: a counter is published with or without `_total`."""
    if family is None:
        return None
    for name in (PREFIX + family, PREFIX + family.removesuffix("_total"), PREFIX + family + "_total"):
        if name in families:
            return name
    return PREFIX + family


def delta(before, after, family, divisor, label=None):
    if family is None:
        return "-"
    family = named(after, family) if named(after, family) in after else named(before, family)
    first, last = total(before, family, label), total(after, family, label)
    if first is None or last is None:
        return "-"
    grown = (last - first) / divisor
    return f"{grown:.1f}" if divisor != 1 else f"{grown:.0f}"


def mean_ms(before, after, family, label):
    """The mean of what a histogram observed between the scrapes, in ms; "-" where nothing."""
    grown = []
    for part in ("_sum", "_count"):
        first = total(before, PREFIX + family + part, label)
        last = total(after, PREFIX + family + part, label)
        if last is None:
            return "-"
        grown.append(last - (first or 0))
    return f"{grown[0] / grown[1] * 1000:.1f}" if grown[1] else "-"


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
    header = ["node", "cell"] + [column for column, _ in COUNTS]
    header += [column.replace("_bytes", "_mib") for column, _ in BYTES]
    header += [column for column, _ in FIRST_BYTE]
    header += [column for column, _, _ in OWN] + [column for column, _, _ in OWN_MIB]
    print("\t".join(header))
    for pair in pairs:
        cell, _, node = pair.rpartition(".")
        before = scrape(os.path.join(directory, pair + ".before.prom"))
        after = scrape(os.path.join(directory, pair + ".after.prom"))
        row = [node if cell else "-", cell or pair]
        row += [delta(before, after, family, 1) for _, family in COUNTS]
        row += [delta(before, after, family, MIB) for _, family in BYTES]
        row += [
            mean_ms(before, after, FIRST_BYTE_FAMILY, ("source", source)) for _, source in FIRST_BYTE
        ]
        row += [delta(before, after, family, 1, label) for _, family, label in OWN]
        row += [delta(before, after, family, MIB, label) for _, family, label in OWN_MIB]
        print("\t".join(row))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

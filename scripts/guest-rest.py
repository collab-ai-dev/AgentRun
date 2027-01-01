#!/usr/bin/env python3
"""Waits until a guest rests, judged from outside by the processor time of its VMM.

    scripts/guest-rest.py --pid VMM --report FILE [--every S] [--below CPUS] [--quiet S] [--limit S]

A macOS disk does the work of its first start for many minutes, one process after another. An image
that is sealed before that work is done does it again in every sandbox. Nothing is asked of the
guest here: a question is work too, and the names of the processes change with each version.

The rule: every reading of one whole quiet time (60 s) is below a fifth of a CPU. A pause between
two processes is shorter than that and does not count. A guest at rest reads 0.01 to 0.04.

FILE gets the readings and what they led to, as JSON, for the report of the image. The exit code is
0 once the guest rests, 1 when it has not within the limit (such an image is not to be published),
and 2 when the VMM ended or cannot be read.
"""

import argparse
import json
import os
import sys
import time

EVERY_S = 10
BELOW_CPUS = 0.2
QUIET_S = 60
LIMIT_S = 40 * 60


class Rest:
    """The rule over readings that are taken one after another."""

    def __init__(self, below=BELOW_CPUS, quiet_s=QUIET_S, limit_s=LIMIT_S):
        self.below, self.quiet_s, self.limit_s = below, quiet_s, limit_s
        self.quiet_since = None
        self.readings = []

    def take(self, since_s, at_s, cpus):
        """One reading: the CPUs used from `since_s` to `at_s`. True once the guest rests, False
        once the limit has passed, None while it goes on."""
        self.readings.append({"at_s": round(at_s, 1), "cpus": round(cpus, 3)})
        if cpus >= self.below:
            self.quiet_since = None
        elif self.quiet_since is None:
            self.quiet_since = since_s
        if self.quiet_since is not None and at_s - self.quiet_since >= self.quiet_s:
            return True
        return False if at_s >= self.limit_s else None


def cpu_seconds(pid):
    """The processor time of the process `pid`, its guest's included; none once it is gone."""
    try:
        with open(f"/proc/{pid}/stat", encoding="ascii", errors="replace") as stat:
            # The program's name stands in brackets and may hold blanks and brackets.
            fields = stat.read().rpartition(")")[2].split()
    except (FileNotFoundError, ProcessLookupError):
        return None
    if not fields or fields[0] in ("Z", "X"):
        return None
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def wait(rule, every_s, used, clock=time.monotonic, sleep=time.sleep):
    """Takes a reading every `every_s` seconds from `used`: what the rule says, and none when the
    VMM ended."""
    began = clock()
    last_at, last = 0.0, used()
    while last is not None:
        sleep(every_s)
        at, now = clock() - began, used()
        if now is None:
            break
        said = rule.take(last_at, at, (now - last) / max(at - last_at, 0.001))
        if said is not None:
            return said
        last_at, last = at, now
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--pid", type=int, required=True, help="the VMM's process")
    parser.add_argument("--report", required=True, help="where the readings go")
    parser.add_argument("--every", type=float, default=EVERY_S)
    parser.add_argument("--below", type=float, default=BELOW_CPUS)
    parser.add_argument("--quiet", type=float, default=QUIET_S)
    parser.add_argument("--limit", type=float, default=LIMIT_S)
    options = parser.parse_args()
    rule = Rest(options.below, options.quiet, options.limit)
    said = wait(rule, options.every, lambda: cpu_seconds(options.pid))
    verdict = {True: "rests", False: "never rested", None: "the VMM ended"}[said]
    after = rule.readings[-1]["at_s"] if rule.readings else 0
    with open(options.report, "w", encoding="utf-8") as report:
        json.dump(
            {
                "verdict": verdict,
                "after_s": after,
                "below_cpus": options.below,
                "quiet_s": options.quiet,
                "readings": rule.readings,
            },
            report,
            indent=1,
        )
        report.write("\n")
    print(f"guest-rest: {verdict} after {after:.0f} s", file=sys.stderr)
    return {True: 0, False: 1, None: 2}[said]


if __name__ == "__main__":
    sys.exit(main())

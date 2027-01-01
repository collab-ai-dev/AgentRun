#!/usr/bin/env python3
"""Tests of trace-rtnl.sh: the table that it makes of a trace's events."""

import json
import os
import subprocess
import tempfile
import unittest

TRACE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "trace-rtnl.sh")


class Table(unittest.TestCase):
    def table(self, *events, top="20"):
        with tempfile.NamedTemporaryFile("w", suffix=".json") as handle:
            handle.writelines(line + "\n" for line in events)
            handle.flush()
            call = ["bash", TRACE, "--top", top, "--events", handle.name]
            ran = subprocess.run(call, capture_output=True, text=True, check=False)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        head, *rows = ran.stdout.splitlines()
        self.assertEqual(head.split("\t")[:5], ["program", "pid", "holds", "held_ms", "held_max_ms"])
        return [row.split("\t") for row in rows], ran.stderr

    @staticmethod
    def map(name, values):
        return json.dumps({"type": "map", "data": {name: values}})

    def test_the_longest_holder_comes_first_with_what_it_waited(self):
        events = (
            json.dumps({"type": "attached_probes", "data": {"probes": 8}}),
            self.map("@holds", {"70,agentrund": 9, "912,containerd": 3}),
            self.map("@held", {"70,agentrund": 900, "912,containerd": 41500}),
            self.map("@held_most", {"70,agentrund": 200, "912,containerd": 40000}),
            self.map("@waits", {"70,agentrund": 2, "33,ip, or so": 1}),
            self.map("@waited", {"70,agentrund": 40100, "33,ip, or so": 5}),
            self.map("@waited_most", {"70,agentrund": 40000, "33,ip, or so": 5}),
            "a line that is no record",
        )
        rows, said = self.table(*events)
        self.assertEqual(
            rows,
            [
                ["containerd", "912", "3", "41.500", "40.000", "0", "0.000", "0.000"],
                ["agentrund", "70", "9", "0.900", "0.200", "2", "40.100", "40.000"],
                ["ip, or so", "33", "0", "0.000", "0.000", "1", "0.005", "0.005"],
            ],
        )
        self.assertIn("3 processes held the lock for 42.400 ms", said)
        rows, _ = self.table(*events, top="1")
        self.assertEqual([row[0] for row in rows], ["containerd"])

    def test_a_host_where_nobody_took_the_lock_has_an_empty_table(self):
        rows, said = self.table()
        self.assertEqual(rows, [])
        self.assertIn("0 processes", said)


if __name__ == "__main__":
    unittest.main()

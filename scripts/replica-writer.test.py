#!/usr/bin/env python3
"""Tests of the replica drill's guest writer and of its check, without a guest: the writer runs as a
process here, a replica is a copy of its files made page by page while it is stopped, and a recovered
guest is that copy with a writer that goes on in it. Each fault that the check is there for is planted
in the copy, for a check that passes on both shows nothing."""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "replica-writer.py")
PAGE = 4096


def run(*arguments):
    return subprocess.run([sys.executable, SCRIPT, *arguments], capture_output=True, text=True, check=False)


class Guest:
    """A directory for the disk, one for the memory, and the writer over both."""

    def __init__(self, root):
        self.disk, self.memory = os.path.join(root, "disk"), os.path.join(root, "memory")
        os.makedirs(self.disk, exist_ok=True)
        os.makedirs(self.memory, exist_ok=True)
        self.writer = None

    def places(self):
        return ["--dir", self.disk, "--memory", self.memory]

    def start(self):
        self.writer = subprocess.Popen([sys.executable, SCRIPT, "write", *self.places(), "--pause", "0"])

    def write(self, blocks):
        done = run("write", *self.places(), "--pause", "0", "--limit", str(blocks))
        assert done.returncode == 0, done.stderr

    def end(self):
        self.writer.kill()
        self.writer.wait()

    def last(self):
        n, text = run("last", "--dir", self.disk).stdout.split()
        return int(n), text

    def after(self, n):
        """Waits until the writer is past `n`."""
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            answer = run("last", "--dir", self.disk)
            if answer.returncode == 0 and int(answer.stdout.split()[0]) > n:
                return
            time.sleep(0.02)
        raise AssertionError(f"the writer did not pass block {n}")


def copy(source, target, skip=lambda place, page: False):
    """One round: the pages of the source that differ, but for those that `skip` leaves out."""
    for place in ("disk", "memory"):
        directory = getattr(source, place)
        for name in os.listdir(directory):
            with open(os.path.join(directory, name), "rb") as handle:
                new = handle.read()
            path = os.path.join(getattr(target, place), name)
            old = b""
            if os.path.exists(path):
                with open(path, "rb") as handle:
                    old = handle.read()
            kept = bytearray(new)
            for at in range(0, len(old), PAGE):
                if old[at : at + PAGE] != new[at : at + PAGE] and skip(f"{place}/{name}", at // PAGE):
                    kept[at : at + PAGE] = old[at : at + PAGE].ljust(len(kept[at : at + PAGE]), b"\0")
            with open(path, "wb") as handle:
                handle.write(kept)


class Replica(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.root, True)
        self.guest = Guest(os.path.join(self.root, "guest"))
        self.replica = Guest(os.path.join(self.root, "replica"))
        self.seen = []

    def sample(self):
        self.seen.append(self.guest.last())
        return self.seen[-1][0]

    def judged(self, first, floor, cold=True):
        samples, path = os.path.join(self.root, "samples"), os.path.join(self.root, "report.json")
        with open(samples, "w") as handle:
            for n, text in self.seen:
                handle.write(f"seen {n} {text}\n")
        checked = run("check", *self.replica.places(), "--samples", samples)
        self.assertEqual(checked.stderr, "")
        report = json.loads(checked.stdout)
        # Only a Linux guest's root can drop its page cache.
        if cold:
            report["cold"] = True
        with open(path, "w") as handle:
            json.dump(report, handle)
        verdict = run("judge", "--report", path, "--first", str(first), "--floor", str(floor))
        return report, verdict.returncode, verdict.stdout

    def lost_host(self, blocks=60, rounds=3, skip=lambda place, page: False):
        """A full copy, delta rounds and a lost host; answers the two bounds the drill would have."""
        self.guest.write(blocks)
        copy(self.guest, self.replica)
        first = floor = self.sample()
        for _ in range(rounds):
            floor = self.sample()
            self.guest.write(blocks)
            copy(self.guest, self.replica, skip)
        self.sample()
        # What was written after the last round is lost with the host.
        self.guest.write(blocks)
        self.sample()
        # The recovered guest writes on before the drill stops it.
        self.replica.write(5)
        return first, floor

    def test_a_replica_with_its_delta_rounds_passes(self):
        first, floor = self.lost_host()
        report, status, said = self.judged(first, floor)
        self.assertEqual(status, 0, said)
        self.assertEqual((first, floor), (59, 179))
        self.assertEqual((report["last"], report["held"], report["lost"]), (244, 239, 299))
        self.assertIn("NOTE last block 244; came back with at least 239", said)
        self.assertIn("180 of the checked blocks came back by a delta round", said)

    def test_a_replica_of_only_the_first_copy_does_not_pass(self):
        # The recovered guest is well past the first copy's number by then, for it wrote on.
        first, floor = self.lost_host(rounds=0)
        self.replica.write(200)
        self.assertGreater(self.replica.last()[0], first)
        _, status, said = self.judged(first, floor)
        self.assertEqual(status, 1)
        self.assertIn("FAIL no delta round was exercised", said)

    def test_a_replica_that_stayed_a_round_behind_does_not_pass(self):
        first, _ = self.lost_host()
        self.guest.write(10)
        _, status, said = self.judged(first, self.sample())
        self.assertEqual(status, 1)
        self.assertIn("FAIL the guest lost more than its last round", said)
        self.assertNotIn("no delta round", said)

    def skipped(self, place, words, key):
        first, floor = self.lost_host(skip=lambda at, page: at == place and page % 2 == 1)
        report, status, said = self.judged(first, floor)
        self.assertEqual(status, 1)
        self.assertEqual(report[key], list(range(61, 240, 2)))
        self.assertRegex(said, rf"FAIL 90 of 245 blocks {words} are wrong: 61, 63, 65, .* and 82 more")

    def test_a_disk_delta_that_skips_every_other_page_does_not_pass(self):
        self.skipped("disk/blocks", "on its disk", "wrong_file")

    def test_a_memory_delta_that_skips_every_other_page_does_not_pass(self):
        self.skipped("memory/blocks", "in its memory", "wrong_memory")

    def test_an_empty_delta_does_not_pass(self):
        # The journal's own pages came with each round, and no block did.
        first, floor = self.lost_host(skip=lambda at, page: at.endswith("blocks"))
        _, status, said = self.judged(first, floor)
        self.assertEqual(status, 1)
        self.assertIn("FAIL 180 of 245 blocks on its disk are wrong: 60, 61", said)
        self.assertIn("FAIL 180 of 245 blocks in its memory are wrong: 60, 61", said)

    def test_a_journal_with_a_lost_page_does_not_pass(self):
        first, floor = self.lost_host(blocks=100, skip=lambda at, page: at == "disk/journal" and page == 1)
        report, status, said = self.judged(first, floor)
        self.assertEqual(status, 1)
        self.assertIsNotNone(report["journal_broken_at"])
        self.assertIn("FAIL the recovered journal is broken at line", said)

    def test_the_ring_holds_the_last_turn_only(self):
        self.guest.write(5000)
        copy(self.guest, self.replica)
        self.sample()
        report, _, _ = self.judged(0, 0)
        # The slot after the last line may be half written, so its older block is not asked for.
        self.assertEqual((report["first_checked"], report["checked"]), (905, 4095))
        self.assertEqual((report["wrong_file"], report["wrong_memory"]), ([], []))

    def test_a_writer_stopped_anywhere_leaves_whole_blocks(self):
        self.guest.start()
        self.addCleanup(self.guest.end)
        for _ in range(6):
            self.guest.after(self.seen[-1][0] if self.seen else 0)
            self.guest.writer.send_signal(signal.SIGSTOP)
            copy(self.guest, self.replica)
            self.sample()
            self.guest.writer.send_signal(signal.SIGCONT)
        self.guest.after(self.seen[-1][0])
        self.sample()
        report, status, said = self.judged(self.seen[0][0], self.seen[-2][0])
        self.assertEqual(status, 0, said)
        self.assertEqual(report["held"], self.seen[-2][0])

    def test_a_clean_move_loses_nothing(self):
        first, _ = self.lost_host()
        copy(self.guest, self.replica)
        report, status, said = self.judged(first, self.seen[-1][0])
        self.assertEqual(status, 0, said)
        self.assertEqual(report["last"], self.guest.last()[0])
        self.assertIsNone(report["lost"])

    def test_blocks_out_of_the_page_cache_say_nothing_of_the_disk(self):
        if os.path.exists("/proc/sys/vm/drop_caches"):
            self.skipTest("this host may drop its cache")
        first, floor = self.lost_host()
        report, status, said = self.judged(first, floor, cold=False)
        self.assertFalse(report["cold"])
        self.assertEqual(status, 1)
        self.assertIn("FAIL the disk's blocks were read from the guest's memory", said)

    def test_no_report_does_not_pass(self):
        path = os.path.join(self.root, "none.json")
        for text in ("", "null", "{}", '{"last": 4}'):
            with open(path, "w") as handle:
                handle.write(text)
            verdict = run("judge", "--report", path, "--first", "1", "--floor", "2")
            self.assertEqual((verdict.returncode, verdict.stdout), (1, "FAIL the recovered guest gave no report of its blocks\n"))


if __name__ == "__main__":
    unittest.main()

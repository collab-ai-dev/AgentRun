#!/usr/bin/env python3
"""Tests of the recordings' converter: its commands run in this machine's bash, as a guest runs them."""

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import types
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))
PATH = os.path.join(SCRIPTS, "replay-recordings.py")
SPEC = importlib.util.spec_from_file_location("replay_recordings", PATH)
recordings = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(recordings)


def call(tool, at, end, **given):
    return {"tool": tool, "input": given, "timestamp": at, "end_timestamp": end}


class Recordings(unittest.TestCase):
    def setUp(self):
        self.dir = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)
        recordings.STATE = os.path.join(self.dir, "state")
        os.mkdir(os.path.join(self.dir, "work"))
        self.options = types.SimpleNamespace(workdir=os.path.join(self.dir, "work"), python_env="/no/env")
        # A machine without coreutils has no `timeout`: this one runs the command and nothing more.
        self.bin = os.path.join(self.dir, "bin")
        os.mkdir(self.bin)
        with open(os.path.join(self.bin, "timeout"), "w", encoding="utf-8") as out:
            out.write('#!/bin/sh\nshift 3\nexec "$@"\n')
        os.chmod(os.path.join(self.bin, "timeout"), 0o755)

    def steps(self, *calls):
        return recordings.steps_of(list(calls), self.options)

    def play(self, step):
        env = {**os.environ, "PATH": self.bin + os.pathsep + os.environ["PATH"]}
        return subprocess.run(["bash", "-c", step["command"]], capture_output=True, text=True, check=False, env=env)

    def test_a_change_of_directory_holds_for_the_next_call(self):
        first, second, third = self.steps(
            call("Bash", 0, 1, command="mkdir -p a/b && cd a/b"),
            call("Bash", 2, 3, command="pwd; cd ..; exit 4"),
            call("Bash", 4, 5, command="pwd"))
        self.assertEqual(self.play(first).returncode, 0)
        done = self.play(second)
        self.assertEqual((done.returncode, done.stdout.strip()), (4, f"{self.dir}/work/a/b"))
        self.assertEqual(self.play(third).stdout.strip(), f"{self.dir}/work/a")

    def test_the_text_of_a_command_arrives_as_it_was_written(self):
        text = """printf '%s|' "a \\"b\\"" 'c$HOME' "数据 é" `echo tick`
cat <<'END'
$(not run) "quoted" 'single'
END"""
        plain = subprocess.run(["bash", "-c", text], capture_output=True, text=True, check=True).stdout
        self.assertIn("数据 é", plain)
        self.assertEqual(self.play(self.steps(call("Bash", 0, 1, command=text))[0]).stdout, plain)

    def test_a_file_is_written_edited_and_read(self):
        path = f"{self.dir}/work/new dir/it's.txt"
        steps = self.steps(
            call("Write", 0, 1, file_path=path, content="one 'x'\ntwo x\nthree\n"),
            call("Edit", 2, 3, file_path=path, old_string="x", new_string='"é"\n'),
            call("Edit", 4, 5, file_path=path, old_string="nowhere", new_string=""),
            call("Read", 6, 7, file_path=path, offset=2, limit=2))
        self.assertEqual([step["kind"] for step in steps], ["edit", "edit", "edit", "read"])
        self.assertEqual([self.play(step).returncode for step in steps[:3]], [0, 0, 3])
        with open(path, encoding="utf-8") as text:
            self.assertEqual(text.read(), "one '\"é\"\n'\ntwo x\nthree\n")
        self.assertEqual(self.play(steps[3]).stdout.split(), ["1", "'", "2", "two", "x"])

    def test_the_pauses_are_what_lies_between_the_calls(self):
        steps = self.steps(
            call("Bash", "2026-01-01T00:00:10Z", "2026-01-01T00:00:12.500Z", command="ls"),
            # Another tool's time is a part of the pause.
            call("Task", "2026-01-01T00:00:13Z", "2026-01-01T00:00:14Z"),
            call("Bash", "2026-01-01T00:00:15Z", None, command="never ended"),
            call("Bash", "2026-01-01T00:00:17Z", "2026-01-01T00:00:20Z", command="ls"),
            # It overlaps the one before, and the last ended before that one did.
            call("Bash", "2026-01-01T00:00:18Z", "2026-01-01T00:00:21Z", command="ls"),
            call("Bash", "2026-01-01T00:00:19Z", "2026-01-01T00:00:20Z", command="ls"))
        self.assertEqual([(step["gap_ms"], step["recorded_ms"]) for step in steps],
                         [(0, 2500), (4500, 3000), (0, 1000), (0, 0)])

    def test_a_command_has_the_first_kind_that_matches(self):
        for command, kind in [
            ("cd /x && pip install -e . && pytest", "network"), ("python -m pytest -k a", "test"),
            ("make test", "test"), ("make -j4", "build"), ("python setup.py build_ext", "build"),
            ("python3 -c 'print(1)'", "python"), ("git diff HEAD", "git"), ("git clone x", "network"),
            ("cd /testbed && ls -la", "look"), ("sed -n 1,5p a", "look"), ("sed -i s/a/b/ a", "other"),
            ("mkdir a", "other"),
        ]:
            self.assertEqual(recordings.kind_of(command), kind, command)

    def test_a_search_keeps_the_flags_of_its_call(self):
        grep, glob = self.steps(
            call("Grep", 0, 1, pattern="a b", path="/x y", output_mode="content", **{"-n": True, "-A": 2}, head_limit=5),
            call("Glob", 2, 3, pattern="**/*.py"))
        self.assertEqual(grep["command"], "rg --hidden --glob '!.git' -n -A 2 -e 'a b' -- '/x y' | head -n 5")
        self.assertEqual(glob["command"], f"rg --files --hidden --glob '!.git' --glob '**/*.py' -- {self.dir}/work")

    def test_the_files_hold_the_recordings_of_each_template(self):
        for name, calls in [("one", [call("Bash", 0, 1, command="ls")]), ("none", [call("Task", 0, 1)])]:
            with open(f"{self.dir}/{name}.json", "w", encoding="utf-8") as out:
                json.dump(calls, out)

        def convert(*records):
            given = [word for record in records for word in ("--record", record)]
            return subprocess.run([sys.executable, PATH, *given, "--out", self.dir + "/out"], capture_output=True,
                                  text=True, check=False)

        done = convert(f"3={self.dir}/one.json", f"3={self.dir}/one.json")
        self.assertEqual((done.returncode, done.stdout), (0, "3: 2 recordings, 2 calls: look=2\n"))
        with open(self.dir + "/out/3.json", encoding="utf-8") as text:
            read = json.load(text)
        self.assertEqual([one["name"] for one in read], ["one", "one"])
        self.assertEqual(set(read[0]["steps"][0]), {"gap_ms", "recorded_ms", "kind", "command"})
        self.assertNotEqual(convert(f"0={self.dir}/none.json").returncode, 0)


if __name__ == "__main__":
    unittest.main()

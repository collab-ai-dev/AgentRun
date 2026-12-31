#!/usr/bin/env python3
"""Writes the recordings that agentrun-bench-density plays, from records of a coding agent's tool calls.

    scripts/replay-recordings.py --record ID=FILE... --out DIR [--workdir DIR] [--python-env DIR]

ID is what the template's business service answers; repeated, a template has several recordings and
its sandboxes play them in turn. A record is a JSON list of calls {tool, input, timestamp,
end_timestamp}, each time in seconds or as ISO 8601. <out>/<ID>.json is the list of its recordings:
[{"name", "steps": [{"gap_ms", "recorded_ms", "kind", "command"}]}].

Bash, Read, Edit, Write, Grep and Glob become commands of the guest; the time of any other call is
part of the pause. A call without an end is left out. A pause is never below 0: of two calls that
overlap, the second begins where the first ends.

A Bash call runs in a bash of its own, without standard input, in the directory that the one before
it ended in (the first in --workdir), with the task's own Python environment (--python-env) first,
and within its own limit (120 s, at most 300 s). Its text travels in base64, so quotes, newlines and
other scripts' letters arrive as they were written.

Records and the files of their tasks are other people's work under licences of their own: keep them
out of the repository.
"""

import argparse
import base64
import datetime
import json
import os
import re
import shlex
import sys

STATE = "/tmp/.replay"
LIMIT_MS, LIMIT_MOST_MS = 120_000, 300_000
READ_LINES = 2_000

# The edits run under the image's own Python: the task's environment plays no part.
EDIT = """import base64,sys
path,old,new,every=sys.argv[1:5]
old,new=(base64.b64decode(part).decode() for part in (old,new))
text=open(path,encoding="utf-8",newline="").read()
if not old or old not in text: sys.exit(3)
open(path,"w",encoding="utf-8",newline="").write(text.replace(old,new) if every=="1" else text.replace(old,new,1))"""
WRITE = """import base64,os,sys
path=sys.argv[1]
os.makedirs(os.path.dirname(path) or ".",exist_ok=True)
open(path,"wb").write(base64.b64decode(sys.argv[2]))"""

NETWORK = re.compile(
    r"\b(pip3?|uv pip)\s+(install|download)\b|\bapt(-get)?\s|\b(conda|mamba)\s+(install|create|update)\b"
    r"|\bnpm\s+(i|ci|install)\b|\bcurl\b|\bwget\b|\bgit\s+(clone|fetch|pull|push|ls-remote)\b"
    r"|\bgh\s+(pr|api|repo|issue|release|run)\b"
)
TEST = re.compile(
    r"\b(pytest|unittest|tox|nosetests|nox)\b|\bmanage\.py\s+test\b|\bgo\s+test\b|\bmake\s+(test|check)\b"
)
BUILD = re.compile(r"\b(make|gcc|g\+\+|cmake)(\s|$)|\bsetup\.py\b")
PYTHON = re.compile(r"\bpython[0-9.]*(\s|$)")
GIT = re.compile(r"\bgit\s")
LOOK = re.compile(
    r"^\s*(cd\s+[^;&|]+&&\s*)?(ls|cat|head|tail|grep|rg|find|wc|sed\s+-n|file|stat|pwd|tree|which|echo|awk)(\s|$)"
)


def die(message):
    print(f"replay-recordings: {message}", file=sys.stderr)
    sys.exit(1)


def b64(text):
    return base64.b64encode(text.encode()).decode()


def kind_of(command):
    """What a shell command does: the first that matches."""
    for kind, pattern in [("network", NETWORK), ("test", TEST), ("build", BUILD), ("python", PYTHON), ("git", GIT),
                          ("look", LOOK)]:
        if pattern.search(command):
            return kind
    return "other"


def bash(call, options):
    text = call["command"]
    limit = min(int(call.get("timeout") or LIMIT_MS), LIMIT_MOST_MS)
    seconds = max(1, (limit + 999) // 1000)
    env = options.python_env
    lines = [
        f"mkdir -p {STATE}",
        f'cd "$(cat {STATE}/cwd 2> /dev/null || echo {shlex.quote(options.workdir)})" 2> /dev/null || cd /',
        "export GIT_AUTHOR_NAME=agent GIT_AUTHOR_EMAIL=agent@invalid",
        "export GIT_COMMITTER_NAME=agent GIT_COMMITTER_EMAIL=agent@invalid",
        f"export PATH={shlex.quote(env + '/bin')}:$PATH",
        f'for site in {shlex.quote(env)}/lib/python*/site-packages; do [ -d "$site" ] && '
        'export PYTHONPATH="$site${PYTHONPATH:+:$PYTHONPATH}"; done',
        # The directory is written as the call exits, however it does.
        f"timeout -k 5 {seconds} bash -c \"trap 'pwd > {STATE}/cwd' EXIT",
        f'$(printf %s {b64(text)} | base64 -d)" < /dev/null',
    ]
    return "\n".join(lines), kind_of(text)


def read(call, _):
    first = max(1, int(call.get("offset") or 1))
    last = first + max(1, int(call.get("limit") or READ_LINES)) - 1
    return f"sed -n '{first},{last}p' {shlex.quote(call['file_path'])} | cat -n", "read"


def python(script, *arguments):
    return " ".join(["/usr/bin/python3 -I -c", shlex.quote(script), *map(shlex.quote, arguments)])


def edit(call, _):
    every = "1" if call.get("replace_all") else "0"
    old, new = b64(call["old_string"]), b64(call["new_string"])
    return python(EDIT, call["file_path"], old, new, every), "edit"


def write(call, _):
    return python(WRITE, call["file_path"], b64(call["content"])), "edit"


def limited(command, call):
    limit = call.get("head_limit")
    return (f"{command} | head -n {int(limit)}" if limit else command), "search"


def grep(call, options):
    words = ["rg", "--hidden", "--glob", "!.git"]
    mode = call.get("output_mode") or "files_with_matches"
    words += {"files_with_matches": ["-l"], "count": ["-c"]}.get(mode, [])
    for flag in ["-i", "-n"]:
        if call.get(flag):
            words.append(flag)
    for flag in ["-A", "-B", "-C"]:
        if call.get(flag) is not None:
            words += [flag, str(int(call[flag]))]
    if call.get("multiline"):
        words += ["-U", "--multiline-dotall"]
    if call.get("glob"):
        words += ["--glob", call["glob"]]
    if call.get("type"):
        words += ["--type", call["type"]]
    words += ["-e", call["pattern"], "--", call.get("path") or options.workdir]
    return limited(shlex.join(words), call)


def glob(call, options):
    words = ["rg", "--files", "--hidden", "--glob", "!.git", "--glob", call["pattern"], "--"]
    return limited(shlex.join([*words, call.get("path") or options.workdir]), call)


TOOLS = {"Bash": bash, "Read": read, "Edit": edit, "Write": write, "Grep": grep, "Glob": glob}


def seconds(value):
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if isinstance(value, str) and value:
        moment = datetime.datetime.fromisoformat(value.replace("Z", "+00:00"))
        if moment.tzinfo is None:
            moment = moment.replace(tzinfo=datetime.timezone.utc)
        return moment.timestamp()
    return None


def steps_of(record, options):
    """The steps of a record's calls, in the order they began."""
    calls = []
    for call in record:
        begin, end = seconds(call.get("timestamp")), seconds(call.get("end_timestamp"))
        if call.get("tool") in TOOLS and begin is not None and end is not None:
            calls.append((begin, end, call))
    calls.sort(key=lambda call: call[0])
    steps, before = [], None
    for begin, end, call in calls:
        command, kind = TOOLS[call["tool"]](call.get("input") or {}, options)
        started = begin if before is None else max(begin, before)
        steps.append({
            "gap_ms": 0 if before is None else round(max(0.0, begin - before) * 1000),
            "recorded_ms": round(max(0.0, end - started) * 1000),
            "kind": kind,
            "command": command,
        })
        before = max(end, started)
    return steps


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--record", action="append", required=True, metavar="ID=FILE")
    parser.add_argument("--out", required=True, metavar="DIR")
    parser.add_argument("--workdir", default="/testbed", help="where the first call runs (default /testbed)")
    parser.add_argument("--python-env", default="/opt/conda/envs/testbed", help="the task's Python environment")
    options = parser.parse_args()
    recordings = {}
    for item in options.record:
        number, equals, path = item.partition("=")
        if not equals or not number or "/" in number:
            die(f"{item!r} is not ID=FILE")
        with open(path, encoding="utf-8") as handle:
            record = json.load(handle)
        try:
            steps = steps_of(record, options)
        except (AttributeError, KeyError, TypeError, ValueError) as error:
            die(f"{path}: {type(error).__name__}: {error}")
        if not steps:
            die(f"{path} holds no call of the sandbox")
        name = os.path.splitext(os.path.basename(path))[0]
        recordings.setdefault(number, []).append({"name": name, "steps": steps})
    os.makedirs(options.out, exist_ok=True)
    for number, of_template in recordings.items():
        with open(os.path.join(options.out, f"{number}.json"), "w", encoding="utf-8") as handle:
            json.dump(of_template, handle, ensure_ascii=False)
        calls = [step["kind"] for recording in of_template for step in recording["steps"]]
        kinds = " ".join(f"{kind}={calls.count(kind)}" for kind in sorted(set(calls)))
        print(f"{number}: {len(of_template)} recordings, {len(calls)} calls: {kinds}")


if __name__ == "__main__":
    main()

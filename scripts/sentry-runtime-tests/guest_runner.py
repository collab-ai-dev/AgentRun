#!/usr/bin/env python3
"""Run one runtime's test suite inside the guest, one unit at a time, natively or each unit in a sentry.

Usage:
    guest_runner.py <native|sentry> <jobs> <seconds|0> [regex] [1|0]

jobs is the guest's vCPU count and the workers of a pass; seconds is each unit's time limit (0: the
runtime's own); regex keeps the units whose name, or one of whose tests, it finds (empty: every
unit); the last word runs each failed unit once more (1, the default) or not (0).

The image's build wrote /etc/sentry-runtime/{name,workdir,env}: the runtime, the working directory
and the environment (KEY=VALUE lines) that Docker would give each test. The suite is picked by the
letters that start the runtime's name:

    python  each module of regrtest's list; JUnit gives its cases
    go      each test of `go tool dist test -list`; the files of $GOROOT/test in batches of 100
    nodejs  each test file of test/; sequential/, benchmark/ and internet/ one at a time, last
    php     the .phpt files in batches of 200, one batch at a time
    java    jtreg's tests of four groups in batches of 100

Results go to the results disk at /res:

    /res/<mode>.tsv          runtime, test, status, seconds and `skip` for a test that skipped itself
    /res/<mode>.reasons.tsv  runtime, test and why, for each skipped test
    /res/out-<mode>/<unit>   the output of each unit that still fails; php/ and jtr/ beside them
                             hold the files of a failed PHP or jtreg test

A test is `module::Class.case` (Python), `package::Test` (Go), the test file (Node.js, PHP, Java, and
Go's test directory); a unit with cases has a line of its own with its status. A test that its unit
never reported takes the unit's status: 124 at the time limit. A suite that lists no unit fails.

Standard library only.
"""

import concurrent.futures
import hashlib
import json
import os
import re
import resource
import shutil
import signal
import subprocess
import sys
import threading
import time
import xml.etree.ElementTree as ET

sys.dont_write_bytecode = True
# In the guest the helper lies beside this script; in the repository, one directory up.
sys.path[:0] = [os.path.dirname(os.path.abspath(__file__)), os.path.dirname(os.path.dirname(os.path.abspath(__file__)))]
from sentry_binds import binds  # noqa: E402

RES = "/res"
SCRATCH = "/tmp/rt"
CONFIG = "/etc/sentry-runtime"
SENTRY_BIN = "/sentry/agentrun-sentry"
LOCK_ORDER = "AGENTRUN_SENTRY_LOCK_ORDER_LOG"
DEFAULT_PATH = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
# A listing command's limit: Python's and Go's lists are quick, jtreg reads every test file.
LIST_SECONDS = {"python": 600, "go": 600, "java": 1800}

PHP_KIND = "(?:PASS|FAIL|SKIP|BORK|XFAIL|LEAK|WARN|XLEAK)"
PHP_RESULT = re.compile(r"(?:^|\r)(%s(?:&%s)*)\s(?:(?!\n%s[\s&])[^\r])*?\[(\S+\.phpt)\]"
                        r"(?:[ \t]+reason:[ \t]*([^\r\n]*))?" % (PHP_KIND, PHP_KIND, PHP_KIND), re.M)
JAVA_SKIP = re.compile(r"(^(sun\/security)|(java\/util\/stream)|(java\/time)| )")
FAILURE_LINE = re.compile(r'"Action":"fail"|FAIL|^ERROR:|^not ok|^TEST RESULT: Failed|Error:|panic:|fatal error|timed out')
JAVA_RESULT = re.compile(r"^(Passed|FAILED|Error):\s+(\S+)", re.M)
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
TAP_SKIP = re.compile(r"#\s*skip\b", re.I)
NODE_UNRUN = "tools/test.py: no tests to run (a status file skips it, or it is no test)"

# What PHP's database tests reach: the servers services.sh starts natively beside the suite.
PHP_ENV = {
    "MYSQL_TEST_HOST": "127.0.0.1",
    "MYSQL_TEST_PORT": "3306",
    "MYSQL_TEST_USER": "root",
    "MYSQL_TEST_PASSWD": "root",
    "MYSQL_TEST_DB": "test",
    "MYSQL_TEST_SOCKET": "/run/mysqld/mysqld.sock",
    "PDO_MYSQL_TEST_DSN": "mysql:host=127.0.0.1;port=3306;dbname=test",
    "PDO_MYSQL_TEST_USER": "root",
    "PDO_MYSQL_TEST_PASS": "root",
    "PDO_MYSQL_TEST_HOST": "127.0.0.1",
    "PDO_MYSQL_TEST_PORT": "3306",
    "PDO_MYSQL_TEST_SOCKET": "/run/mysqld/mysqld.sock",
    "PGSQL_TEST_CONNSTR": "host=127.0.0.1 port=5432 dbname=test user=postgres password=postgres",
    "PDO_PGSQL_TEST_DSN": "pgsql:host=127.0.0.1 port=5432 dbname=test user=postgres password=postgres",
    "TEST_FPM_RUN_AS_ROOT": "1",
    "USER": "root",
}


def usage():
    sys.stderr.write(__doc__)
    sys.exit(2)


def config(name):
    try:
        with open(os.path.join(CONFIG, name)) as f:
            return f.read()
    except OSError as e:
        sys.exit("guest_runner: %s: the runner runs in a runtime image's guest" % e)


def image_env():
    env = {}
    for line in config("env").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            env[key] = value
    env.setdefault("HOME", "/root")
    env.setdefault("PATH", DEFAULT_PATH)
    if os.environ.get(LOCK_ORDER):
        env[LOCK_ORDER] = os.environ[LOCK_ORDER]
    return env


class Unit:
    """One run of the suite: its command, the tests it was listed with, and how its output reads."""

    def __init__(self, name, cmd, parse, tests=(), env=None, serial=False, floor=0, prepare=None, **extra):
        self.name = name
        self.cmd = cmd
        self.parse = parse
        self.tests = list(tests)
        self.env = env or {}
        self.serial = serial
        self.floor = floor
        self.prepare = prepare
        self.extra = extra


def listing(cmd, env, language):
    """What a listing command printed on its stdout, run natively in the working directory (its
    stdin is the runner's). Its exit status does not matter: a tool that exits non-zero after it
    printed its list still listed those tests, and each of them is recorded. A listing that prints
    nothing shows the tail of its stderr."""
    out = subprocess.run(cmd, cwd=WORKDIR, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         timeout=LIST_SECONDS[language])
    listed, err = out.stdout.decode("utf-8", "replace"), out.stderr.decode("utf-8", "replace")
    if out.returncode != 0:
        print("listing: %s exited with %d; what it listed is kept" % (" ".join(cmd), out.returncode), flush=True)
    if not listed.strip():
        sys.stderr.write(err[-4000:])
    return listed


def batches(names, size, prefix, make):
    return [make("%s-%03d" % (prefix, i // size), names[i:i + size]) for i in range(0, len(names), size)]


def unit_status(status):
    return (status, False, None)


# ---------------------------------------------------------------- Python


def python_units(env, rx):
    modules = []
    for line in listing(["./python", "-m", "test", "--list-tests"], env, "python").splitlines():
        line = line.strip()
        if line:
            modules.append(line[len("test."):] if line.startswith("test.") else line)
    return [Unit(m, ["./python", "-m", "test", "-W", "-u", "all,-audio,-curses,-gui,-largefile",
                     "--tempdir", "{tmp}/regrtest", "--junit-xml", python_xml(m), m],
                 parse_python, prepare=lambda m=m: remove(python_xml(m)))
            for m in sorted(set(modules))]


def python_xml(module):
    return os.path.join(SCRATCH, "py-%s.xml" % module)


def parse_python(unit, status, out):
    m = unit.name
    results = {}
    said = re.search(r"(?m)\b(?:test\.)?%s skipped -- (.*)$" % re.escape(m), out)
    if status == 4:
        results[m] = (0, True, "regrtest: no tests ran")
    elif status == 0 and said:
        results[m] = (0, True, said.group(1))
    else:
        results[m] = unit_status(status)
    path = python_xml(m)
    if not os.path.exists(path):
        return results
    try:
        prefix = "test.%s." % m
        for case in ET.parse(path).getroot().iter("testcase"):
            name = case.get("name", "")
            if case.get("classname"):
                name = case.get("classname") + "." + name
            if name.startswith(prefix):
                name = name[len(prefix):]
            if case.find("failure") is not None or case.find("error") is not None:
                result = (1, False, None)
            elif case.find("skipped") is not None:
                skipped = case.find("skipped")
                result = (0, True, skipped.get("message") or skipped.text or "skipped")
            else:
                result = (0, False, None)
            # A case reported twice keeps its last answer.
            results["%s::%s" % (m, name)] = result
    finally:
        remove(path)
    return results


# ---------------------------------------------------------------- Go


def go_units(env, rx):
    names = [line.strip() for line in listing(["go", "tool", "dist", "test", "-list"], env, "go").splitlines()]
    # The dist tests take the doubled time scale; the test directory's batches run at Go's own.
    units = [Unit(name, ["go", "tool", "dist", "test", "-json", "-no-rebuild", "-run", "^%s$" % re.escape(name)],
                  parse_go, env={"GO_TEST_TIMEOUT_SCALE": "2"})
             for name in sorted(n for n in names if n)]
    root = os.path.join(env.get("GOROOT") or "/usr/local/go", "test")
    files = []
    for base, dirs, names in os.walk(root):
        dirs.sort()
        for n in names:
            rel = os.path.relpath(os.path.join(base, n), root)
            if rel.endswith(".go") and not re.match(r"^(bench|stress)/", rel) and ".dir" not in rel:
                files.append(rel)
    files = [f for f in sorted(files) if rx is None or rx.search(f)]

    def testdir(name, batch):
        run = "-run=Test/(%s)$" % "|".join(re.escape(f) for f in batch)
        return Unit(name, ["go", "test", "-json", "cmd/internal/testdir", run], parse_go_testdir, tests=batch)

    return units + batches(files, 100, "testdir", testdir)


def go_events(out):
    for line in out.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if isinstance(event, dict):
            yield event


def go_reason(said):
    """The reason of a skip: the test's output before it, less go test's own `=== ` and `--- ` lines."""
    lines = [line for line in "".join(said).splitlines() if not line.startswith(("=== ", "--- "))]
    return " ".join(" ".join(lines).split())[-300:] or "skipped"


def parse_go(unit, status, out):
    """Top-level tests of each package, with the reason of a skip from the output before it. A test
    reported twice (a run of each -cpu value) keeps its last answer."""
    results = {unit.name: unit_status(status)}
    said = {}
    for e in go_events(out):
        test, package, action = e.get("Test"), e.get("Package"), e.get("Action")
        if not test or not package or "/" in test:
            continue
        key = "%s::%s" % (package, test)
        if action == "output":
            said.setdefault(key, []).append(e.get("Output", ""))
        elif action in ("pass", "fail", "skip"):
            result = {"pass": (0, False, None), "fail": (1, False, None)}.get(action)
            results[key] = result or (0, True, go_reason(said.get(key, [])))
    return results


def parse_go_testdir(unit, status, out):
    found, said = {}, {}
    for e in go_events(out):
        test, action = e.get("Test") or "", e.get("Action")
        if not test.startswith("Test/"):
            continue
        name = test[len("Test/"):]
        if action == "output":
            said.setdefault(name, []).append(e.get("Output", ""))
        elif action in ("pass", "fail", "skip"):
            found[name] = {"pass": (0, False, None), "fail": (1, False, None)}.get(action) or (
                0, True, go_reason(said.get(name, [])))
    return {f: found.get(f, unit_status(status)) for f in unit.tests}


# ---------------------------------------------------------------- Node.js


NODE_SERIAL = ("sequential/", "benchmark/", "internet/")


def node_units(env, rx):
    # Every file of test/ that is named as a test, fixtures and node_modules included: a file that
    # tools/test.py does not run is recorded as a skip with the reason why.
    root = os.path.join(WORKDIR, "test")
    files = []
    for base, dirs, names in os.walk(root):
        dirs.sort()
        for n in names:
            if re.match(r"^test-[^-].+\.js$", n):
                files.append(os.path.relpath(os.path.join(base, n), root))
    units = []
    for f in sorted(files):
        timeout = 360 if f.startswith("internet/") else 180
        units.append(Unit(f, ["/usr/bin/python3.10", "tools/test.py", "--timeout=%d" % timeout, "-p", "tap", f],
                          parse_node, tests=[f], env={"NODE_TEST_DIR": "{tmp}"},
                          serial=f.startswith(NODE_SERIAL), floor=timeout + 60))
    return units


def parse_node(unit, status, out):
    """tools/test.py's verdict of the file: only the file's own TAP line counts, as tools/test.py
    judges it (exit 0 with `not ok` is a flaky test in dontcare mode, a pass)."""
    f = unit.name
    if "No tests to run." in out:
        return {f: (0, True, NODE_UNRUN)}
    own = re.search(r"\b(not ok|ok) \d+ %s(?=\s|$)([^\n]*)" % re.escape(f[:-len(".js")]), out)
    if status == 0 and own is None:
        return {f: (0, True, "no TAP result")}
    if status == 0 and own.group(1) == "ok" and TAP_SKIP.search(own.group(2)):
        said = own.group(2).split("#", 1)[1].strip()
        said = re.sub(r"(?i)^skip\b", "", said).strip()
        # A bare number is node:test's count of skipped subtests: the file ran.
        if not re.fullmatch(r"\d+", said):
            return {f: (0, True, said or "skipped")}
    return {f: unit_status(status)}


# ---------------------------------------------------------------- PHP


PHP_REPORT_BYTES = 200000


def php_units(env, rx):
    files = []
    for base, dirs, names in os.walk(WORKDIR):
        dirs.sort()
        for n in names:
            if n.endswith(".phpt"):
                files.append(os.path.relpath(os.path.join(base, n), WORKDIR))
    files = [f for f in sorted(files) if rx is None or rx.search(f)]
    php_env = dict(PHP_ENV, NO_INTERACTION="1", TEST_PHP_ARGS="-j%d" % JOBS)

    def batch(name, tests):
        return Unit(name, ["make", "test", "TESTS=" + " ".join(tests)], parse_php, tests=tests, env=php_env)

    return batches(files, 200, "php", batch)


def parse_php(unit, status, out):
    found = {}
    for m in PHP_RESULT.finditer(ANSI.sub("", out)):
        kinds, path, reason = m.group(1).split("&"), m.group(2), m.group(3)
        if path.startswith(WORKDIR + "/"):
            path = path[len(WORKDIR) + 1:]
        if all(k in ("PASS", "XFAIL", "WARN") for k in kinds):
            found[path] = (0, False, None)
        elif kinds == ["SKIP"]:
            found[path] = (0, True, (reason or "").strip() or "skipped")
        else:
            found[path] = (1, False, None)
    results = {t: found.get(t, unit_status(status)) for t in unit.tests}
    for t, (s, _, _) in results.items():
        if s != 0:
            for ext in (".diff", ".out"):
                src = os.path.join(WORKDIR, t[:-len(".phpt")] + ext)
                if os.path.exists(src):
                    keep_file(src, "php", sanitized(t[:-len(".phpt")]) + ext, PHP_REPORT_BYTES)
    return results


# ---------------------------------------------------------------- Java


JTREG_DIR = "/var/tmp/jtreg"
JDK_TESTS = "/root/jdk/test/jdk"
JDK_NATIVE = "/root/jdk-native"


def java_units(env, rx):
    out = listing(["jtreg", "-dir:" + JDK_TESTS, "-ignore:quiet", "-a", "-listtests", "-tl:200",
                   ":jdk_core", ":jdk_svc", ":jdk_sound", ":jdk_imageio"], env, "java")
    listed = sorted(t.strip() for t in out.splitlines() if t.strip())
    # The batches follow the sorted list, so a batch holds the same tests in each run.
    tests = [t for t in listed if not JAVA_SKIP.search(t)]
    tests = [t for t in tests if rx is None or rx.search(t)]
    native = ["-nativepath:" + JDK_NATIVE] if os.path.isdir(JDK_NATIVE) else []

    def batch(name, chunk):
        top = os.path.join(JTREG_DIR, "jt-" + name[len("jtreg-"):])
        return Unit(name, ["jtreg", "-agentvm", "-dir:" + JDK_TESTS, "-noreport", "-timeoutFactor:5",
                           "-verbose:summary", "-tl:200", "-w:" + os.path.join(top, "work"),
                           "-r:" + os.path.join(top, "report")] + native + chunk,
                    parse_java, tests=chunk, prepare=lambda: shutil.rmtree(top, ignore_errors=True), top=top)

    return batches(tests, 100, "jtreg", batch)


def parse_java(unit, status, out):
    found = {t: (0 if kind == "Passed" else 1) for kind, t in JAVA_RESULT.findall(out)}
    results = {t: unit_status(found.get(t, status)) for t in unit.tests}
    work = os.path.join(unit.extra["top"], "work")
    for t, (s, _, _) in results.items():
        if s != 0:
            path, _, ident = t.partition("#")
            jtr = os.path.join(work, os.path.splitext(path)[0] + ("_" + ident if ident else "") + ".jtr")
            if os.path.exists(jtr):
                keep_file(jtr, "jtr", t + ".jtr")
    shutil.rmtree(unit.extra["top"], ignore_errors=True)
    return results


# ---------------------------------------------------------------- the passes

SUITES = {
    # language: (default limit in seconds, unit workers or None for JOBS, lister)
    "python": (1200, None, python_units),
    "go": (1200, None, go_units),
    "nodejs": (300, None, node_units),
    "php": (1800, 1, php_units),
    "java": (5400, None, java_units),
}


def remove(path):
    try:
        os.unlink(path)
    except FileNotFoundError:
        pass


def sanitized(name):
    return re.sub(r"[^A-Za-z0-9_.-]", "_", name)


def safe(name):
    return sanitized(name)[:180]


def keep_file(src, kind, name, most=None):
    """A copy of a failed test's file under out-<mode>/<kind>/<name>: the first `most` bytes, or all."""
    directory = os.path.join(OUT, kind)
    os.makedirs(directory, exist_ok=True)
    try:
        if most is None:
            shutil.copyfile(src, os.path.join(directory, safe(name)))
        else:
            with open(src, "rb") as f, open(os.path.join(directory, name), "wb") as g:
                g.write(f.read(most))
    except OSError as e:
        print("cannot keep %s: %s" % (src, e), flush=True)


def unit_tmp(unit):
    tmp = os.path.join(SCRATCH, "u" + hashlib.sha1(unit.name.encode()).hexdigest()[:12])
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    return tmp


def resolve(word, env):
    """The sentry searches no PATH: a bare name becomes its full path. A path (`./python`) stays as
    it is, relative to the unit's working directory, so the program sees the argv[0] it was given."""
    if "/" in word:
        return word
    return shutil.which(word, path=env.get("PATH", DEFAULT_PATH)) or word


def run_unit(unit, limit):
    if unit.prepare:
        unit.prepare()
    tmp = unit_tmp(unit)
    env = dict(ENV)
    env.update({k: v.replace("{tmp}", tmp) for k, v in unit.env.items()})
    env["TMPDIR"] = tmp
    cmd = [w.replace("{tmp}", tmp) for w in unit.cmd]
    cmd[0] = resolve(cmd[0], env)
    if MODE == "sentry":
        cmd = SENTRY + ["--exec"] + cmd
    start = time.monotonic()
    try:
        p = subprocess.Popen(cmd, cwd=WORKDIR, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, start_new_session=True)
    except OSError as e:
        out, status = ("cannot start %s: %s\n" % (cmd[0], e)).encode(), 127
    else:
        try:
            out, _ = p.communicate(timeout=limit)
            status = p.returncode
        except subprocess.TimeoutExpired:
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            try:
                out, _ = p.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                p.kill()
                out = b""
            out = (out or b"") + b"\n(no output after the kill)\n"
            status = 124
    seconds = time.monotonic() - start
    shutil.rmtree(tmp, ignore_errors=True)
    text = out.decode("utf-8", "replace")
    try:
        tests = unit.parse(unit, status, text)
    except Exception as e:  # noqa: BLE001 - a parser that breaks must not lose the unit
        tests = {t: unit_status(status) for t in (unit.tests or [unit.name])}
        text += "\n[runner: the output did not parse (%r); each test takes the unit's status %d]\n" % (e, status)
    tests = {k: (s, skip, reason, seconds) for k, (s, skip, reason) in tests.items()}
    failed = any(r[0] != 0 for r in tests.values()) or (status != 0 and not tests)
    return status, tests, failed, text


def keep(unit, status, text):
    """The output of a unit that still fails, under a count of its failure lines: its head, the
    failure lines of its middle, its tail."""
    failures = sum(1 for line in text.splitlines() if FAILURE_LINE.search(line))
    if len(text) > 28000:
        middle = [line for line in text[20000:-8000].splitlines() if FAILURE_LINE.search(line)][:2000]
        text = (text[:20000] + "\n...\n" + "\n".join(middle)[:200000] + "\n...\n" + text[-8000:])
    with open(os.path.join(OUT, safe(unit.name)), "w") as f:
        f.write("failure lines %d\n%s" % (failures, text))


def run_pool(units, workers, limit_of, results, kept, label):
    """Every unit once: the others in a pool of `workers`, then the serial ones one by one.

    results is one map from test to result, written key by key as each unit finishes: a unit that
    finishes later wins a test that two units report, and a rerun replaces only the tests it
    reports."""
    lock = threading.Lock()
    done = [0, 0]

    def one(unit):
        status, tests, failed, text = run_unit(unit, limit_of(unit))
        with lock:
            results.update(tests)
            if failed:
                kept[unit.name] = (status, text)
            else:
                kept.pop(unit.name, None)
            done[0] += 1
            done[1] += failed
            if done[0] % 100 == 0:
                print("%sprogress %d of %d units, failed %d" % (label, done[0], len(units), done[1]), flush=True)

    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, workers)) as pool:
        for f in [pool.submit(one, u) for u in units if not u.serial]:
            f.result()
    for u in units:
        if u.serial:
            one(u)
    return [u for u in units if u.name in kept]


def write(merged, mode):
    clean = lambda s: s.replace("\t", " ").replace("\n", " ")  # noqa: E731
    failing = skipped = 0
    with open(os.path.join(RES, mode + ".tsv"), "w") as f, open(os.path.join(RES, mode + ".reasons.tsv"), "w") as r:
        for key in sorted(merged):
            status, skip, reason, seconds = merged[key]
            f.write("%s\t%s\t%d\t%.2f%s\n" % (NAME, clean(key), status, seconds, "\tskip" if skip else ""))
            failing += status != 0
            if skip:
                skipped += 1
                r.write("%s\t%s\t%s\n" % (NAME, clean(key), " ".join((reason or "").split())))
    print("recorded %d failing %d skipped %d" % (len(merged), failing, skipped), flush=True)


def main(argv):
    global MODE, JOBS, NAME, WORKDIR, ENV, SENTRY, OUT
    if not 3 <= len(argv) <= 5 or argv[0] not in ("native", "sentry"):
        usage()
    try:
        MODE, JOBS, seconds = argv[0], int(argv[1]), int(argv[2])
    except ValueError:
        usage()
    if JOBS < 1 or seconds < 0:
        usage()
    rx = re.compile(argv[3]) if len(argv) > 3 and argv[3] else None
    rerun = (argv[4] if len(argv) > 4 else "1") != "0"

    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    limit = 32768 if hard == resource.RLIM_INFINITY else min(32768, hard)
    resource.setrlimit(resource.RLIMIT_NOFILE, (limit, hard))

    NAME = config("name").strip()
    WORKDIR = config("workdir").strip() or "/"
    ENV = image_env()
    OUT = os.path.join(RES, "out-" + MODE)
    os.makedirs(OUT, exist_ok=True)
    os.makedirs(SCRATCH, exist_ok=True)
    os.chdir(WORKDIR)
    if MODE == "sentry":
        SENTRY = [SENTRY_BIN, "--confine", "/run/sentry-root", *binds(SENTRY_BIN, "/", "/tmp", "/run", "/dev/shm"),
                  "--uid", "0", "--gid", "0", "--cwd", WORKDIR]

    language = re.match("[a-z]+", NAME)
    if not language or language.group(0) not in SUITES:
        sys.exit("runtime %s: no suite of this runner" % NAME)
    default, unit_jobs, lister = SUITES[language.group(0)]
    unit_jobs = unit_jobs or JOBS
    units = lister(ENV, rx)
    if rx is not None:
        units = [u for u in units if rx.search(u.name) or any(rx.search(t) for t in u.tests)]
    if not units:
        sys.exit("runtime %s: no unit to run; nothing is recorded" % NAME)
    print("runtime %s units %d tests listed %d" % (NAME, len(units), sum(max(1, len(u.tests)) for u in units)),
          flush=True)

    base = seconds or default

    def limit_of(unit):
        return max(base, unit.floor)

    results, kept = {}, {}
    failed = run_pool(units, unit_jobs, limit_of, results, kept, "")
    print("first pass done, units %d failed %d" % (len(units), len(failed)), flush=True)
    if rerun and failed:
        again = len(failed)
        failed = run_pool(failed, min(unit_jobs, max(2, JOBS // 4)), limit_of, results, kept, "again: ")
        print("second pass done, units %d failed %d" % (again, len(failed)), flush=True)
    for unit in units:
        if unit.name in kept:
            keep(unit, *kept[unit.name])
    write(results, MODE)
    return 0


MODE = JOBS = NAME = WORKDIR = ENV = OUT = None
SENTRY = []

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

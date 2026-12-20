#!/usr/bin/env python3
"""Inside the guest: run every case of every gVisor syscall-test binary as a process of its own.

Usage:
    guest_runner.py <native|sentry> <jobs> <seconds> [binary regex]

The binaries are /gv/bin/*_test (those that the regex matches, when one is given). Each binary's
cases come from --gtest_list_tests; each case runs as `<binary> --gtest_filter=<case>`, natively or
in a fresh sentry, with the environment replaced by PATH, HOME and LANG (and the lock-order
variable where it is set) and a scratch directory of its own (mkdtemp's mode 0700, as gVisor's
native runner makes it) as TEST_TMPDIR and TMPDIR. A case's stdin is the runner's: the guest's
console. The cases of some binaries run in a network namespace of their own, in both modes; the
binaries of external networking run last, with a default route that is removed after them (a route
that cannot be set ends the mode's run, which then writes no results).

A first pass runs every case with <jobs> workers and <seconds> a case; each failed case runs again
with fewer workers and 30 s, and the second answer is recorded. A timed-out case is killed by its
process group (status 124); a negative status is the signal that ended it.

Writes /res/<mode>.tsv (binary, case, status, seconds; sorted), /res/<mode>-skipped.tsv (binary,
case, the place and the condition of gtest's skip) and /res/out-<mode>/<binary.case> (the status
and the output of each case that still fails: above 6000 bytes, its first 6000 and its last 2000).
"""

import concurrent.futures
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True
# In the guest the helper lies beside this script; in the repository, one directory up.
sys.path[:0] = [os.path.dirname(os.path.abspath(__file__)), os.path.dirname(os.path.dirname(os.path.abspath(__file__)))]

from sentry_binds import binds  # noqa: E402

BIN = "/gv/bin"
RES = "/res"
SCRATCH = "/tmp/gvt"
SENTRY_BIN = "/sentry/agentrun-sentry"
RETRY_LIMIT = 30
LIST_LIMIT = 60
KEEP_HEAD, KEEP_TAIL = 6000, 2000
CASE_LIMITS = {("alarm_test", "AlarmTest.Restart"): 60}
ISOLATED = re.compile(r"_isolated_test$|^proc_net_test$|^socket_stress_test$|^socket_inet_loopback_nogotsan_test$"
                      r"|^socket_ipv[46]_udp_unbound_loopback(_nogotsan|_netlink)?_test$|^socket_ip_unbound_netlink_test$"
                      r"|^socket_netlink_route_test$")
EXTERNAL = re.compile(r"_external_networking_test$")
NETNS = ["unshare", "--net", "--", "sh", "-c", 'ip link set lo up && exec "$@"', "sh"]
SKIP = re.compile(rb"^(\S+:\d+): Skipped\n(.*?)\n?\[  SKIPPED \]", re.M | re.S)
LOCK_ORDER_LOG = "AGENTRUN_SENTRY_LOCK_ORDER_LOG"

ENV = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "HOME": "/root", "LANG": "C"}
if os.environ.get(LOCK_ORDER_LOG):
    ENV[LOCK_ORDER_LOG] = os.environ[LOCK_ORDER_LOG]

MODE = LIMIT = JOBS = None
SENTRY = []
PRINT = threading.Lock()


def say(text):
    with PRINT:
        print(text, flush=True)


def skip_reason(out):
    m = SKIP.search(out)
    if not m:
        return None
    condition = b" ".join(m.group(2).split()).decode("utf-8", "replace")
    return m.group(1).decode("utf-8", "replace"), condition[:300]


def cases_of(binary):
    """The cases a binary lists, whatever its exit status: a binary that exits non-zero after it
    printed its list still listed those cases."""
    try:
        listed = subprocess.run([os.path.join(BIN, binary), "--gtest_list_tests"], cwd="/tmp", env=ENV,
                                capture_output=True, timeout=LIST_LIMIT)
    except (OSError, subprocess.SubprocessError) as error:
        say(f"cannot list {binary} {error}")
        return []
    if listed.returncode != 0:
        say(f"the list of {binary} exited with {listed.returncode}; its listed cases are kept")
    cases, suite = [], None
    for line in listed.stdout.decode("utf-8", "replace").splitlines():
        if not line.strip() or line.startswith("Running"):
            continue
        if not line.startswith(" "):
            suite = line.split("#", 1)[0].strip()
        elif suite is not None:
            cases.append(suite + line.split("#", 1)[0].strip())
    return cases


def run_case(binary, case, limit=None):
    """(status, seconds, output) of one case."""
    limit = max(limit or LIMIT, CASE_LIMITS.get((binary, case), 0))
    os.makedirs(SCRATCH, exist_ok=True)
    # mkdtemp's 0700, as gVisor's native runner leaves it: the known failures were recorded with it.
    # A case that drops to another user cannot reach its files here and fails in both modes.
    tmp = tempfile.mkdtemp(dir=SCRATCH)
    env = dict(ENV, TEST_TMPDIR=tmp, TMPDIR=tmp)
    target = [os.path.join(BIN, binary), f"--gtest_filter={case}"]
    if binary == "setgid_test":
        target.append("--groups=1001,1002")
    cmd = SENTRY + ["--exec"] + target if MODE == "sentry" else target
    if ISOLATED.search(binary):
        cmd = NETNS + cmd
    start = time.monotonic()
    try:
        proc = subprocess.Popen(cmd, cwd="/tmp", env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                start_new_session=True)
    except OSError as error:
        shutil.rmtree(tmp, ignore_errors=True)
        return 127, 0.0, f"cannot start: {error}\n".encode()
    try:
        out, _ = proc.communicate(timeout=limit)
        status = proc.returncode
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError:
            pass
        try:
            out, _ = proc.communicate(timeout=30)
        except subprocess.TimeoutExpired:
            out = b""
        status = 124
    seconds = time.monotonic() - start
    shutil.rmtree(tmp, ignore_errors=True)
    return status, seconds, out or b""


def keep(binary, case, status, out):
    name = re.sub(r"[^A-Za-z0-9_.-]", "_", f"{binary}.{case}")[:180]
    directory = os.path.join(RES, f"out-{MODE}")
    os.makedirs(directory, exist_ok=True)
    with open(os.path.join(directory, name), "wb") as f:
        f.write(f"status {status}\n".encode())
        if len(out) > KEEP_HEAD:
            f.write(out[:KEEP_HEAD] + b"\n...\n" + out[-KEEP_TAIL:])
        else:
            f.write(out)


def run_all(cases, results, skipped):
    failed = []
    done = 0

    def first(key):
        status, seconds, out = run_case(*key)
        return key, status, seconds, out

    with concurrent.futures.ThreadPoolExecutor(JOBS) as pool:
        for future in concurrent.futures.as_completed([pool.submit(first, k) for k in cases]):
            key, status, seconds, out = future.result()
            results[key] = (status, seconds)
            if status != 0:
                failed.append(key)
            else:
                reason = skip_reason(out)
                if reason:
                    skipped[key] = reason
            done += 1
            if done % 500 == 0:
                say(f"progress {done} failed {len(failed)}")
    say(f"first pass done, failed {len(failed)}")

    def again(key):
        status, seconds, out = run_case(key[0], key[1], RETRY_LIMIT)
        return key, status, seconds, out

    with concurrent.futures.ThreadPoolExecutor(max(2, JOBS // 4)) as pool:
        for future in concurrent.futures.as_completed([pool.submit(again, k) for k in failed]):
            key, status, seconds, out = future.result()
            results[key] = (status, seconds)
            skipped.pop(key, None)
            if status != 0:
                keep(key[0], key[1], status, out)
            else:
                reason = skip_reason(out)
                if reason:
                    skipped[key] = reason


def main(argv):
    global MODE, LIMIT, JOBS, SENTRY
    if len(argv) not in (3, 4) or argv[0] not in ("native", "sentry") or not argv[1].isdigit() or not argv[2].isdigit():
        print(__doc__.strip(), file=sys.stderr)
        return 2
    MODE, JOBS, LIMIT = argv[0], max(1, int(argv[1])), int(argv[2])
    pick = re.compile(argv[3]) if len(argv) == 4 and argv[3] else None
    SENTRY = [SENTRY_BIN, "--confine", "/run/sentry-root", *binds(SENTRY_BIN, "/", "/tmp", "/run", "/dev/shm", "/gv"),
              "--uid", "0", "--gid", "0", "--cwd", "/tmp"]
    binaries = sorted(b for b in os.listdir(BIN) if b.endswith("_test") and (pick is None or pick.search(b)))
    cases = []
    for binary in binaries:
        cases += [(binary, c) for c in cases_of(binary)]
    say(f"cases {len(cases)} binaries {len(binaries)}")
    results, skipped = {}, {}
    run_all([k for k in cases if not EXTERNAL.search(k[0])], results, skipped)
    external = [k for k in cases if EXTERNAL.search(k[0])]
    if external:
        route = ["ip", "route", "replace", "default", "via", "10.0.2.2", "dev", "eth0"]
        subprocess.run(route, check=True)
        try:
            run_all(external, results, skipped)
        finally:
            subprocess.run(["ip", "route", "del", "default", "via", "10.0.2.2", "dev", "eth0"], check=False)
    with open(os.path.join(RES, f"{MODE}.tsv"), "w") as f:
        for (binary, case), (status, seconds) in sorted(results.items()):
            f.write(f"{binary}\t{case}\t{status}\t{seconds:.2f}\n")
    with open(os.path.join(RES, f"{MODE}-skipped.tsv"), "w") as f:
        for (binary, case), (where, condition) in sorted(skipped.items()):
            f.write(f"{binary}\t{case}\t{where}\t{condition.replace(chr(9), ' ')}\n")
    still = sum(1 for status, _ in results.values() if status != 0)
    say(f"recorded {len(results)} still failing {still} skipped {len(skipped)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

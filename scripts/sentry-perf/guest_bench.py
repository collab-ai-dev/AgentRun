#!/usr/bin/env python3
"""The in-guest runner of the performance comparison: every case in every arm, round by round.

Usage (in the guest, from guest.sh):
    guest_bench.py --cases FILE --res DIR [--arms native,sentry,gvisor] [--rounds 3] [--warmup 1]
                   [--only REGEX] [--sentry /bench/agentrun-sentry] [--sentry-alt PATH]
                   [--gvisor-flags FLAGS] [--sample-ms 200] [--skip JSON]

Each run of a case in an arm gets a cgroup of its own, so the CPU and the peak memory count every
process the arm started (the sandbox's own included) and a kill ends them all. Every process of an
arm starts in a session of its own and inherits the runner's standard input. A sampler thread
records the run's cgroups and the guest's totals inside the measured windows only. The arm order
rotates from round to round. Console lines: SANITY, ENV, PLAN, === ROUND, RESULT, FAILOUT, WARN,
CASES LEFT OUT, ARMS FAILED SANITY, BENCH DONE. Exits non-zero when no arm passed its sanity run.
"""

import argparse
import ctypes
import json
import os
import re
import shlex
import shutil
import signal
import statistics
import subprocess
import sys
import threading
import time
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from parse import client_errors, parse_metric, parse_more  # noqa: E402
from sentry_binds import binds  # noqa: E402

CGROUP = "/sys/fs/cgroup/bench"
WORK = "/work"
CASE_MOUNTS = ("/work/nas", "/work/fuse", "/work/ovl")
ENV = {
    "PATH": "/opt/gvisor:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/opt/bench/lmbin",
    "HOME": "/root",
    "LANG": "C.UTF-8",
    "TMPDIR": "/work/tmp",
    "TERM": "dumb",
}
GVISOR_FLAGS = [
    "--platform=systrap",
    "--network=host",
    "--overlay2=none",
    "--directfs=true",
    "--ignore-cgroups",
    "--file-access-mounts=exclusive",
    "--host-settings=enforce",
]
GVISOR_ROOT = "/run/runsc"
BUNDLES = "/run/bundles"
RUNSC = "/opt/gvisor/runsc"
CAPS = [
    "CAP_CHOWN", "CAP_DAC_OVERRIDE", "CAP_DAC_READ_SEARCH", "CAP_FOWNER", "CAP_FSETID", "CAP_KILL",
    "CAP_SETGID", "CAP_SETUID", "CAP_SETPCAP", "CAP_LINUX_IMMUTABLE", "CAP_NET_BIND_SERVICE",
    "CAP_NET_BROADCAST", "CAP_NET_ADMIN", "CAP_NET_RAW", "CAP_IPC_LOCK", "CAP_IPC_OWNER",
    "CAP_SYS_MODULE", "CAP_SYS_RAWIO", "CAP_SYS_CHROOT", "CAP_SYS_PTRACE", "CAP_SYS_PACCT",
    "CAP_SYS_ADMIN", "CAP_SYS_BOOT", "CAP_SYS_NICE", "CAP_SYS_RESOURCE", "CAP_SYS_TIME",
    "CAP_SYS_TTY_CONFIG", "CAP_MKNOD", "CAP_LEASE", "CAP_AUDIT_WRITE", "CAP_AUDIT_CONTROL",
    "CAP_SETFCAP", "CAP_MAC_OVERRIDE", "CAP_MAC_ADMIN", "CAP_SYSLOG", "CAP_WAKE_ALARM",
    "CAP_BLOCK_SUSPEND", "CAP_AUDIT_READ", "CAP_PERFMON", "CAP_BPF", "CAP_CHECKPOINT_RESTORE",
]
# Raise with any change that moves a result: a kept baseline answers only for its number.
MEASURES = 1
ARMS = ("native", "sentry", "gvisor", "gvisor_nofp", "sentry_alt", "sentry_ibpb", "sentry_nolocks", "native_now")
SENTRY_ARMS = ("sentry", "sentry_alt", "sentry_ibpb", "sentry_nolocks")
GVISOR_ARMS = ("gvisor", "gvisor_nofp")
NATIVE_ARMS = ("native", "native_now")
OUT_KEEP = 20000
SANITY = "id -u; uname -r; stat -f -c 'work %T' /work; grep -E '^(Seccomp|NoNewPrivs):' /proc/self/status; cat /proc/self/cgroup"
PR_SET_SPECULATION_CTRL, PR_SPEC_INDIRECT_BRANCH, PR_SPEC_DISABLE = 53, 1, 4

ARGS = None
NCPU = os.cpu_count() or 1
LIBC = ctypes.CDLL(None, use_errno=True)


def log(*words):
    print(*words, flush=True)


def stamp():
    return time.strftime("%H:%M:%S")


def write(path, text):
    try:
        with open(path, "w") as handle:
            handle.write(text)
        return True
    except OSError:
        return False


def read(path, default=""):
    try:
        with open(path) as handle:
            return handle.read()
    except OSError:
        return default


def native(cmd, timeout=600, cwd=WORK):
    """Runs a native command outside any measured part; (status, output)."""
    if not cmd:
        return 0, ""
    try:
        done = subprocess.run(
            ["/bin/bash", "-c", "set -o pipefail\n" + cmd],
            cwd=cwd,
            env=ENV,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=timeout,
        )
        return done.returncode, done.stdout.decode("utf-8", "replace")
    except subprocess.TimeoutExpired as e:
        return 124, (e.output or b"").decode("utf-8", "replace") + "\n(timeout)"


def settle():
    """Writeback of the previous case lands before the next timed part, not inside it."""
    native("sync", timeout=300)


# ---------------------------------------------------------------- cgroups


def cg_setup():
    for parent in ("/sys/fs/cgroup", CGROUP):
        os.makedirs(parent, exist_ok=True)
        if not write(os.path.join(parent, "cgroup.subtree_control"), "+cpu +memory +pids"):
            log("WARN could not enable cpu memory pids in", parent)


# The cgroups made for the current run, and those of them that would not empty.
RUN_CGROUPS = []
STUCK = set()


def cg_make(name):
    """A new cgroup of the current run; a name that exists already fails the run."""
    path = os.path.join(CGROUP, re.sub(r"[^A-Za-z0-9_.-]", "_", name))
    if os.path.exists(path):
        raise RuntimeError("the cgroup %s exists already" % path)
    os.mkdir(path)
    RUN_CGROUPS.append(path)
    return path


def cg_kill(path):
    """Kills every process of the cgroup and removes it; False when it would not empty in 30 s."""
    if not os.path.isdir(path):
        return True
    write(os.path.join(path, "cgroup.kill"), "1")
    deadline = time.time() + 30
    while True:
        try:
            os.rmdir(path)
            return True
        except FileNotFoundError:
            return True
        except OSError:
            if time.time() > deadline:
                STUCK.add(path)
                return False
            write(os.path.join(path, "cgroup.kill"), "1")
            time.sleep(0.1)


def run_begins():
    del RUN_CGROUPS[:]
    STUCK.clear()


def run_ends():
    """Kills the current run's cgroups that are still alive; the paths of those that would not
    empty. A busy cgroup is logged once and never tried again."""
    busy = []
    for path in RUN_CGROUPS:
        if path in STUCK or not cg_kill(path):
            busy.append(path)
            log("WARN cgroup still busy %s" % path)
    run_begins()
    return busy


def cg_cpu(path):
    stat = {}
    for line in read(os.path.join(path, "cpu.stat")).splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1].isdigit():
            stat[parts[0]] = int(parts[1])
    return {k: stat.get(k) for k in ("usage_usec", "user_usec", "system_usec")}


def cg_int(path, name):
    text = read(os.path.join(path, name)).strip()
    return int(text) if text.isdigit() else None


def cg_memory(path):
    memory = {"peak": cg_int(path, "memory.peak"), "current": cg_int(path, "memory.current")}
    stat = {}
    for line in read(os.path.join(path, "memory.stat")).splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1].isdigit():
            stat[parts[0]] = int(parts[1])
    for key in ("anon", "file", "shmem", "kernel", "sock", "file_mapped"):
        memory[key] = stat.get(key)
    return memory


def join_cgroup(cg, ibpb, said):
    """The child's step before exec: into the run's cgroup, then (sentry_ibpb) the barrier. A failure
    is written to the descriptor `said` and raised, so the spawn fails."""

    def step():
        try:
            with open(os.path.join(cg, "cgroup.procs"), "w") as handle:
                handle.write("0")
        except OSError as e:
            os.write(said, ("joining %s: %s" % (cg, e)).encode())
            raise
        if ibpb and LIBC.prctl(PR_SET_SPECULATION_CTRL, PR_SPEC_INDIRECT_BRANCH, PR_SPEC_DISABLE, 0, 0) != 0:
            err = ctypes.get_errno()
            os.write(said, ("prctl of the indirect branch barrier: %s" % os.strerror(err)).encode())
            raise OSError(err, "prctl of the indirect branch barrier")

    return step


# ---------------------------------------------------------------- the guest's own totals


def proc_stat():
    """(total ticks, idle + iowait ticks) of the guest."""
    for line in read("/proc/stat").splitlines():
        if line.startswith("cpu "):
            fields = [int(x) for x in line.split()[1:9]]
            return sum(fields), fields[3] + fields[4]
    return 0, 0


def meminfo(key):
    for line in read("/proc/meminfo").splitlines():
        if line.startswith(key + ":"):
            return int(line.split()[1]) * 1024
    return 0


MEMTOTAL = meminfo("MemTotal")


class Sampler(threading.Thread):
    """Samples the watched cgroups and the guest every --sample-ms; only measured windows count."""

    def __init__(self, period):
        super().__init__(daemon=True)
        self.period = period
        self.lock = threading.Lock()
        self.ticks = []
        self.cgroups = []
        self.window = 0
        self.windows = []
        self.running = False

    def begin(self):
        with self.lock:
            self.ticks, self.cgroups, self.window, self.windows, self.running = [], [], 0, [], True

    def watch(self, cg):
        with self.lock:
            if cg not in self.cgroups:
                self.cgroups.append(cg)

    def open(self):
        self.take(force=True)
        with self.lock:
            self.window = len(self.windows) + 1
            self.windows.append([time.time(), None])
        self.take(force=True)

    def close(self):
        self.take(force=True)
        with self.lock:
            if self.windows and self.windows[-1][1] is None:
                self.windows[-1][1] = time.time()
            self.window = 0

    def take(self, force=False):
        with self.lock:
            if not self.running and not force:
                return
            groups = list(self.cgroups)
            window = self.window
        total, idle = proc_stat()
        tick = {
            "t": time.time(),
            "window": window,
            "total": total,
            "idle": idle,
            "avail": meminfo("MemAvailable"),
            "cg": {},
        }
        for cg in groups:
            usage = cg_cpu(cg).get("usage_usec")
            current = cg_int(cg, "memory.current")
            if usage is not None:
                tick["cg"][os.path.basename(cg)] = (usage, current or 0)
        with self.lock:
            self.ticks.append(tick)

    def run(self):
        while True:
            time.sleep(self.period)
            with self.lock:
                running = self.running and self.window
            if running:
                self.take()

    def end(self, path):
        """Writes the samples file and returns the run's summary."""
        with self.lock:
            ticks, windows, self.running, self.window = self.ticks, self.windows, False, 0
        lines = ["epoch_s cgroup usage_usec memory_bytes guest_ticks guest_idle_ticks guest_available_bytes window"]
        for t in ticks:
            for name, (usage, mem) in sorted(t["cg"].items()) or [("-", (0, 0))]:
                lines.append("%.3f %s %d %d %d %d %d %d" % (t["t"], name, usage, mem, t["total"], t["idle"], t["avail"], t["window"]))
        write(path, "\n".join(lines) + "\n")
        return summarize(ticks, windows)


def summarize(ticks, windows):
    inside = [t for t in ticks if t["window"]]
    cores, busy = [], []
    for a, b in zip(inside, inside[1:]):
        if a["window"] != b["window"]:
            continue
        dt = b["t"] - a["t"]
        if dt <= 0:
            continue
        used = sum(
            (b["cg"][k][0] - a["cg"][k][0]) for k in b["cg"] if k in a["cg"]
        ) / 1e6 / dt
        cores.append((used, dt))
        dtotal = b["total"] - a["total"]
        if dtotal > 0:
            busy.append(((1 - (b["idle"] - a["idle"]) / dtotal) * NCPU, dt))
    mems = [sum(m for _, m in t["cg"].values()) / 2**20 for t in inside]
    used = [(MEMTOTAL - t["avail"]) / 2**20 for t in inside]

    def mean(pairs):
        weight = sum(dt for _, dt in pairs)
        return sum(v * dt for v, dt in pairs) / weight if weight else None

    closed = [w for w in windows if w[1] is not None]
    return {
        "windows": [[round(a, 3), round(b, 3)] for a, b in closed],
        "t_start": round(closed[0][0], 3) if closed else None,
        "t_end": round(closed[-1][1], 3) if closed else None,
        "count": len(inside),
        "cores_mean": mean(cores),
        "cores_peak": max((v for v, _ in cores), default=None),
        "guest_busy_cores_mean": mean(busy),
        "guest_busy_cores_peak": max((v for v, _ in busy), default=None),
        "memory_mean_mib": statistics.fmean(mems) if mems else None,
        "memory_peak_mib": max(mems, default=None),
        "guest_used_mean_mib": statistics.fmean(used) if used else None,
        "guest_used_peak_mib": max(used, default=None),
    }


SAMPLER = None


# ---------------------------------------------------------------- arms


def shell(cmd):
    # The trailing `exit $?` keeps bash from exec'ing a lone command, so the shell stays process 1
    # of a sandbox's PID namespace; pipefail makes a failure left of a pipe fail the run.
    return ["/bin/bash", "-c", "set -o pipefail\n" + cmd + "\nexit $?"]


def ibpb_of(arm):
    return arm == "sentry_ibpb"


CONTAINERS = []


def gvisor_bundle(container, argv, cwd):
    bundle = os.path.join(BUNDLES, container)
    os.makedirs(bundle, exist_ok=True)
    spec = {
        "ociVersion": "1.0.2",
        "process": {
            "terminal": False,
            "user": {"uid": 0, "gid": 0},
            "args": argv,
            "env": ["%s=%s" % kv for kv in ENV.items()],
            "cwd": cwd,
            "capabilities": {k: CAPS for k in ("bounding", "effective", "permitted", "inheritable")},
            "rlimits": [{"type": "RLIMIT_NOFILE", "hard": 1048576, "soft": 1048576}],
            "noNewPrivileges": False,
        },
        "root": {"path": "/", "readonly": False},
        "hostname": "sentry-perf",
        "mounts": [
            {"destination": "/proc", "type": "proc", "source": "proc"},
            {"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "mode=755"]},
            {"destination": "/dev/pts", "type": "devpts", "source": "devpts",
             "options": ["nosuid", "noexec", "newinstance", "ptmxmode=0666", "mode=0620"]},
            {"destination": "/dev/shm", "type": "tmpfs", "source": "shm", "options": ["nosuid", "nodev", "mode=1777"]},
            {"destination": "/sys", "type": "sysfs", "source": "sysfs", "options": ["nosuid", "noexec", "nodev", "ro"]},
            {"destination": WORK, "type": "bind", "source": WORK, "options": ["rbind", "rw"]},
        ],
        "linux": {"namespaces": [{"type": t} for t in ("pid", "ipc", "uts", "mount")]},
    }
    write(os.path.join(bundle, "config.json"), json.dumps(spec, indent=1))
    CONTAINERS.append(container)
    return bundle


def arm_argv(arm, cmd, cwd, container=None):
    argv = shell(cmd)
    if arm in NATIVE_ARMS:
        return argv
    if arm in SENTRY_ARMS:
        binary = ARGS.sentry_alt if arm == "sentry_alt" else ARGS.sentry
        made = [p for p in CASE_MOUNTS if os.path.ismount(p)]
        # sentry_nolocks: the agent's own launch, whose tenants' record locks stay in the sentry's table.
        nolocks = ["--no-guest-record-locks"] if arm == "sentry_nolocks" else []
        return [binary, "--confine", "/run/sentry-root", *binds(binary, "/", WORK, *made, "/dev/shm"),
                "--uid", "0", "--gid", "0", *nolocks, "--cwd", cwd, "--exec"] + argv
    # --gvisor-flags replaces the default set; gvisor_nofp always adds its flag to the set in use.
    flags = shlex.split(ARGS.gvisor_flags) if ARGS.gvisor_flags else list(GVISOR_FLAGS)
    if arm == "gvisor_nofp":
        flags.append("--systrap-disable-fast-path")
    bundle = gvisor_bundle(container, argv, cwd)
    return [RUNSC, "--root=" + GVISOR_ROOT, *flags, "run", "--bundle", bundle, container]


def gvisor_cleanup():
    """Container removal, outside every measured window; a hang is logged, not fatal."""
    while CONTAINERS:
        container = CONTAINERS.pop()
        try:
            subprocess.run([RUNSC, "--root=" + GVISOR_ROOT, "delete", "-force", container],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
        except subprocess.TimeoutExpired:
            log("WARN runsc delete of", container, "hung for 60 s")
        try:
            shutil.rmtree(os.path.join(BUNDLES, container), ignore_errors=True)
        except OSError:
            pass


def container_of(case, arm, rnd, i=0):
    return re.sub(r"[^A-Za-z0-9_-]", "-", "%s-%s-%d-%d" % (case["name"], arm, rnd, i))


def spawn(argv, cwd, cg, out, ibpb=False):
    """One process of an arm: a new session, the runner's standard input, the cgroup `cg`. A failed
    start raises (the run's status becomes `error`)."""
    said, told = os.pipe()
    try:
        return subprocess.Popen(
            argv,
            cwd=cwd,
            env=ENV,
            stdout=out,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            preexec_fn=join_cgroup(cg, ibpb, told),
        )
    except subprocess.SubprocessError as e:
        os.close(told)
        told = None
        why = os.read(said, 4096).decode("utf-8", "replace").strip()
        raise RuntimeError(why or str(e)) from None
    finally:
        os.close(said)
        if told is not None:
            os.close(told)


def run_timed(argv, cwd, cg, timeout, ibpb=False):
    """(status, wall seconds, output) of one timed process, from fork to exit."""
    start = time.monotonic()
    child = spawn(argv, cwd, cg, subprocess.PIPE, ibpb)
    try:
        out, _ = child.communicate(timeout=timeout)
        wall = time.monotonic() - start
        return child.returncode, wall, out.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        write(os.path.join(cg, "cgroup.kill"), "1")
        out, _ = child.communicate()
        return "timeout", time.monotonic() - start, out.decode("utf-8", "replace")


def keep(path, text):
    write(path, text[-OUT_KEEP:])


# ---------------------------------------------------------------- the four kinds


def base_row(case, arm, rnd):
    return {
        "case": case["name"],
        "group": case.get("group", ""),
        "kind": case.get("kind", "batch"),
        "arm": arm,
        "round": rnd,
        "warmup": rnd < ARGS.warmup,
        "status": "error",
        "exit": None,
        "wall_s": None,
        "metric": case.get("metric", "wall_s"),
        "value": None,
        "unit": case.get("unit", "s"),
        "better": case.get("better", "lower"),
        "cpu_usec": None,
        "user_usec": None,
        "system_usec": None,
        "memory": {},
        "out": None,
        "more": {},
    }


def outname(case, arm, rnd):
    return os.path.join(ARGS.res, "out", "%s.%s.%d" % (case["name"], arm, rnd))


def kind_batch(case, arm, rnd, row):
    cwd = case.get("cwd", WORK)
    path = outname(case, arm, rnd)
    rc, text = native(case.get("setup"), 600)
    if rc != 0:
        keep(path, text)
        row.update(status="setup-failed", exit=rc, out=path)
        return
    settle()
    cg = cg_make("%s-%s-%d" % (case["name"], arm, rnd))
    container = container_of(case, arm, rnd)
    argv = arm_argv(arm, case["cmd"], cwd, container)
    SAMPLER.watch(cg)
    SAMPLER.open()
    status, wall, out = run_timed(argv, cwd, cg, case.get("timeout", 300), ibpb_of(arm))
    SAMPLER.close()
    cpu, mem = cg_cpu(cg), cg_memory(cg)
    cg_kill(cg)
    native(case.get("cleanup"), 600)
    keep(path, out)
    metric = case.get("metric", "wall_s")
    value = wall if metric == "wall_s" else parse_metric(case, out)
    ok = status == 0 and value is not None
    row.update(
        status="ok" if ok else "failed",
        exit=status,
        wall_s=round(wall, 6),
        value=value,
        cpu_usec=cpu["usage_usec"],
        user_usec=cpu["user_usec"],
        system_usec=cpu["system_usec"],
        memory=mem,
        out=path,
        more=parse_more(case, out),
    )


def delta(before, after, key):
    a, b = before.get(key), after.get(key)
    return b - a if a is not None and b is not None else None


def kind_server(case, arm, rnd, row):
    """The server runs in the arm, the client natively in a cgroup of its own; the sampler and the
    CPU figures follow the server's cgroup over the client's run."""
    cwd = case.get("cwd", WORK)
    name = "%s-%s-%d" % (case["name"], arm, rnd)
    path = outname(case, arm, rnd)
    rc, text = native(case.get("setup"), 600)
    if rc != 0:
        keep(path, text)
        row.update(status="setup-failed", exit=rc, out=path)
        return
    settle()
    cg = cg_make(name)
    SAMPLER.watch(cg)
    log_path = path + ".server"
    with open(log_path, "wb") as server_log:
        server = spawn(arm_argv(arm, case["server"], cwd, container_of(case, arm, rnd)), cwd, cg, server_log,
                       ibpb_of(arm))
    ready = False
    deadline = time.time() + 60
    while time.time() < deadline and server.poll() is None:
        if native(case["ready"], timeout=20)[0] == 0:
            ready = True
            break
        time.sleep(0.2)
    if not ready:
        cg_kill(cg)
        server.wait()
        native(case.get("cleanup"), 600)
        row.update(status="server-not-ready", exit=server.returncode, out=log_path)
        return
    # A plain bash -c: bash execs a lone client, which is no arm's command.
    ccg = cg_make(name + "-client")
    before = cg_cpu(cg)
    SAMPLER.open()
    status, wall, out = run_timed(["/bin/bash", "-c", case["client"]], WORK, ccg, case.get("timeout", 300))
    SAMPLER.close()
    after = cg_cpu(cg)
    client_cpu = cg_cpu(ccg)
    died = server.poll() is not None
    errors = client_errors(case, out)
    mem = cg_memory(cg)
    cg_kill(ccg)
    cg_kill(cg)
    server.wait()
    native(case.get("cleanup"), 600)
    keep(path, out)
    value = parse_metric(case, out)
    ok = status == 0 and value is not None and not died and not errors
    row.update(
        status="ok" if ok else "failed",
        exit=status,
        wall_s=round(wall, 6),
        value=value,
        cpu_usec=delta(before, after, "usage_usec"),
        user_usec=delta(before, after, "user_usec"),
        system_usec=delta(before, after, "system_usec"),
        client_cpu_usec=client_cpu["usage_usec"],
        memory=mem,
        out=path,
        more=parse_more(case, out),
        server_died=died,
        client_errors=errors,
    )


def kind_start(case, arm, rnd, row):
    """`count` batches of `parallel` sandboxes. A batch's time runs from before the first sandbox's
    command is made (a gVisor bundle is written inside it) to the last exit; the batch shares one
    deadline of the case's timeout, at which its cgroup is killed."""
    cwd = case.get("cwd", WORK)
    count, parallel = int(case.get("count", 30)), int(case.get("parallel", 1))
    limit = float(case.get("timeout", 120))
    times, cpu, failures, failed_out = [], 0, 0, None
    settle()
    for b in range(count):
        cg = cg_make("%s-%s-%d-%d" % (case["name"], arm, rnd, b))
        SAMPLER.watch(cg)
        SAMPLER.open()
        start = time.monotonic()
        children = []
        for i in range(parallel):
            argv = arm_argv(arm, case["cmd"], cwd, container_of(case, arm, rnd, b * parallel + i))
            children.append(spawn(argv, cwd, cg, subprocess.PIPE, ibpb_of(arm)))
        deadline = start + limit
        bad, last_bad = 0, ""
        for child in children:
            try:
                out, _ = child.communicate(timeout=max(1.0, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                write(os.path.join(cg, "cgroup.kill"), "1")
                out, _ = child.communicate()
            if child.returncode != 0:
                bad += 1
                last_bad = out.decode("utf-8", "replace")
        elapsed = time.monotonic() - start
        SAMPLER.close()
        times.append(elapsed * 1000)
        cpu += cg_cpu(cg)["usage_usec"] or 0
        cg_kill(cg)
        gvisor_cleanup()
        if bad:
            failures += bad
            failed_out = "batch %d of %d failed %d\n%s" % (b + 1, count, bad, last_bad)
    ordered = sorted(times)
    row.update(
        status="ok" if failures == 0 else "failed",
        metric="latency",
        unit="ms",
        value=statistics.median(times) if times else None,
        p90_ms=ordered[max(0, int(0.9 * len(ordered)) - 1)] if ordered else None,
        min_ms=ordered[0] if ordered else None,
        cpu_usec=cpu / len(times) if times else None,
        failures=failures,
        parallel=parallel,
    )
    if failed_out is not None:
        path = outname(case, arm, rnd)
        keep(path, failed_out)
        row["out"] = path


def threads_switches(cg):
    """(threads, voluntary + nonvoluntary context switches) of every thread of the cgroup."""
    tids = read(os.path.join(cg, "cgroup.threads")).split()
    total = 0
    for tid in tids:
        for line in read("/proc/%s/status" % tid).splitlines():
            if line.startswith(("voluntary_ctxt_switches:", "nonvoluntary_ctxt_switches:")):
                total += int(line.split()[1])
    return len(tids), total


def kind_idle(case, arm, rnd, row):
    """`instances` sandboxes that sleep. The metric is the cgroup's memory after `settle` s, an
    instance; over the window that follows: CPU, wakeups and threads an instance, the guest's busy
    CPUs, and the window itself (epoch seconds), which the report joins to the host's samples."""
    cwd = case.get("cwd", WORK)
    k = int(case.get("instances", 1))
    settle_s, window = float(case.get("settle", 5)), float(case.get("window", 30))
    settle()
    cg = cg_make("%s-%s-%d" % (case["name"], arm, rnd))
    SAMPLER.watch(cg)
    children = [spawn(arm_argv(arm, case["cmd"].replace("{i}", str(i)), cwd, container_of(case, arm, rnd, i)), cwd, cg,
                      subprocess.DEVNULL, ibpb_of(arm))
                for i in range(k)]
    time.sleep(settle_s)
    current = cg_int(cg, "memory.current") or 0
    mem = cg_memory(cg)
    alive_settled = sum(1 for c in children if c.poll() is None)
    total0, idle0 = proc_stat()
    usage0 = cg_cpu(cg)["usage_usec"] or 0
    _, switches0 = threads_switches(cg)
    t0, w0 = time.monotonic(), time.time()
    SAMPLER.open()
    time.sleep(window)
    SAMPLER.close()
    dt, w1 = time.monotonic() - t0, time.time()
    usage1 = cg_cpu(cg)["usage_usec"] or 0
    threads1, switches1 = threads_switches(cg)
    total1, idle1 = proc_stat()
    alive = min(alive_settled, sum(1 for c in children if c.poll() is None))
    cg_kill(cg)
    for child in children:
        child.wait()
    used = usage1 - usage0
    row.update(
        status="ok" if alive == k else "failed",
        exit=0 if alive == k else 1,
        metric="memory",
        unit="MiB/instance",
        better="lower",
        value=current / k / 2**20,
        memory=mem,
        alive=alive,
        instances=k,
        idle_cpu_pct=used / dt / 1e4 if dt > 0 else None,
        idle_cpu_us_per_s=used / dt / k if dt > 0 else None,
        idle_wakeups_per_s=(switches1 - switches0) / dt / k if dt > 0 else None,
        idle_threads=threads1 / k,
        idle_guest_busy_cores=(1 - (idle1 - idle0) / (total1 - total0)) * NCPU if total1 > total0 else None,
        idle_window=[round(w0, 3), round(w1, 3)],
    )


KINDS = {"batch": kind_batch, "server": kind_server, "start": kind_start, "idle": kind_idle}


def failout(row, path):
    """The last 15 lines of the last 1,500 characters of a file, each cut to 200 characters."""
    for text in read(path)[-1500:].splitlines()[-15:]:
        log("FAILOUT %s %s | %s" % (row["case"], row["arm"], text[:200]))


def emit(row):
    line = json.dumps(row, sort_keys=True)
    log("RESULT " + line)
    with open(os.path.join(ARGS.res, "results.jsonl"), "a") as handle:
        handle.write(line + "\n")
    if row["status"] != "ok":
        base = outname({"name": row["case"]}, row["arm"], row["round"])
        failout(row, base)
        failout(row, base + ".server")


def run_case(case, arm, rnd):
    row = base_row(case, arm, rnd)
    SAMPLER.begin()
    run_begins()
    try:
        KINDS[case.get("kind", "batch")](case, arm, rnd, row)
    except Exception as e:  # any failure of the kind is this run's, not the bench's
        row.update(status="error", error="%s: %s" % (type(e).__name__, e))
    busy = run_ends()
    row["samples"] = SAMPLER.end(outname(case, arm, rnd) + ".samples")
    gvisor_cleanup()
    if busy:
        row["busy"] = busy
        if row["status"] == "ok":
            row["status"] = "cgroup-busy"
    emit(row)


# ---------------------------------------------------------------- the plan


def sha256(path):
    try:
        done = subprocess.run(["sha256sum", path], stdout=subprocess.PIPE, text=True, timeout=120)
        return done.stdout.split()[0] if done.returncode == 0 else None
    except (OSError, subprocess.SubprocessError, IndexError):
        return None


def probe(name, arm, argv_of):
    """(status, wall s, output) of one sanity probe; any failure to start it is its status `error`."""
    run_begins()
    try:
        cg = cg_make(name)
        return run_timed(argv_of(), WORK, cg, 60, ibpb_of(arm))
    except Exception as e:  # a bundle, a spawn or the step before exec: the arm's, not the bench's
        return "error", 0.0, "%s: %s" % (type(e).__name__, e)
    finally:
        run_ends()
        gvisor_cleanup()


def sanity(arms):
    passed = []
    for arm in arms:
        status, wall, out = probe("sanity-" + arm, arm, lambda arm=arm: arm_argv(arm, SANITY, WORK, "sanity-" + arm))
        log("SANITY %s status %s wall_ms %d" % (arm, status, wall * 1000))
        for text in out.splitlines()[:8]:
            log("SANITY %s | %s" % (arm, text))
        if arm == "sentry_ibpb":
            _, _, said = probe("sanity-ibpb-native", arm, lambda: shell("grep SpeculationIndirectBranch /proc/self/status"))
            log("SANITY sentry_ibpb native | %s" % said.strip())
        if status == 0:
            passed.append(arm)
    failed = [a for a in arms if a not in passed]
    if failed:
        log("ARMS FAILED SANITY " + " ".join(failed))
    return passed


KERNEL_SETTINGS = (
    "/sys/kernel/mm/transparent_hugepage/enabled",
    "/sys/kernel/mm/transparent_hugepage/shmem_enabled",
    "/sys/kernel/mm/transparent_hugepage/defrag",
    "/proc/sys/vm/max_map_count",
)


def environment(arms, cases, planned):
    vuln = {}
    vdir = "/sys/devices/system/cpu/vulnerabilities"
    for name in sorted(os.listdir(vdir)) if os.path.isdir(vdir) else []:
        vuln[name] = read(os.path.join(vdir, name)).strip()
    cpu_model = next((l.split(":", 1)[1].strip() for l in read("/proc/cpuinfo").splitlines() if l.startswith("model name")), "")
    runsc = native(RUNSC + " --version", 60)[1].strip() if os.path.exists(RUNSC) else None
    env = {
        "uname": " ".join(os.uname()),
        "cmdline": read("/proc/cmdline").strip(),
        "cpus": NCPU,
        "cpu_model": cpu_model,
        "memtotal": next((l for l in read("/proc/meminfo").splitlines() if l.startswith("MemTotal:")), ""),
        "vulnerabilities": vuln,
        "kernel_settings": {path: read(path).strip() for path in KERNEL_SETTINGS},
        "work_mount": " ".join(native("findmnt -n -o SOURCE,FSTYPE,OPTIONS /work", 30)[1].split()),
        "sentry_sha256": sha256(ARGS.sentry) if os.path.exists(ARGS.sentry) else None,
        "sentry_alt_sha256": sha256(ARGS.sentry_alt) if ARGS.sentry_alt and os.path.exists(ARGS.sentry_alt) else None,
        "runsc_version": runsc,
        "gvisor_flags": ARGS.gvisor_flags or " ".join(GVISOR_FLAGS),
        "image_manifest": read("/opt/bench/MANIFEST"),
        "arms": arms,
        "cases": len(cases),
        "planned": planned,
        "rounds": ARGS.rounds,
        "warmup": ARGS.warmup,
    }
    write(os.path.join(ARGS.res, "environment.json"), json.dumps(env, indent=1, sort_keys=True))
    for key in ("uname", "cmdline", "work_mount", "runsc_version", "gvisor_flags"):
        log("ENV %s %s" % (key, env[key]))
    log("ENV spectre_v2 %s" % vuln.get("spectre_v2", "-"))
    if not env["work_mount"].startswith("/dev/vdc ext4"):
        log("WARN /work is not /dev/vdc ext4: %s" % env["work_mount"])


def plan(cases, arms, skip):
    """{case name: [arms that run it]} and the arms of the plan, native_now included."""
    runs = {}
    for case in cases:
        runs[case["name"]] = [a for a in arms if case["name"] not in skip.get(a, ())]
    if "native" in arms and skip.get("native"):
        for case in cases:
            if case.get("calibration"):
                runs[case["name"]].append("native_now")
    return runs


def main():
    global ARGS, SAMPLER
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--cases", required=True)
    p.add_argument("--res", required=True)
    p.add_argument("--arms", default="native,sentry,gvisor")
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--warmup", type=int, default=1)
    p.add_argument("--only")
    p.add_argument("--sentry", default="/bench/agentrun-sentry")
    p.add_argument("--sentry-alt")
    p.add_argument("--gvisor-flags")
    p.add_argument("--sample-ms", type=int, default=200)
    p.add_argument("--skip")
    ARGS = p.parse_args()

    os.makedirs(os.path.join(ARGS.res, "out"), exist_ok=True)
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    os.makedirs(GVISOR_ROOT, exist_ok=True)
    os.makedirs(BUNDLES, exist_ok=True)
    os.makedirs("/run/sentry-root", exist_ok=True)
    cg_setup()

    arms = [a for a in ARGS.arms.split(",") if a]
    unknown = [a for a in arms if a not in ARMS or a == "native_now"]
    if unknown:
        log("WARN unknown arms: " + " ".join(unknown))
        arms = [a for a in arms if a not in unknown]
    if "sentry_alt" in arms and not ARGS.sentry_alt:
        log("WARN sentry_alt without --sentry-alt: dropped")
        arms.remove("sentry_alt")

    with open(ARGS.cases, "rb") as handle:
        every = tomllib.load(handle)["case"]
    only = re.compile(ARGS.only) if ARGS.only else None
    selected = [c for c in every if not only or only.search(c["name"]) or only.search(c.get("group", ""))]
    skip = {}
    if ARGS.skip:
        with open(ARGS.skip) as handle:
            skip = json.load(handle)
    # A calibration case that --only left out still runs, in native_now alone.
    if "native" in arms and skip.get("native"):
        names = {c["name"] for c in selected}
        for c in every:
            if c.get("calibration") and c["name"] not in names:
                selected.append(c)
                skip.setdefault("native", []).append(c["name"])
                for a in arms:
                    if a != "native":
                        skip.setdefault(a, []).append(c["name"])
    missing = [c["name"] for c in selected if c.get("needs") and not os.path.exists(c["needs"])]
    if missing:
        log("CASES LEFT OUT (missing needs): " + " ".join(missing))
    cases = [c for c in selected if c["name"] not in missing]
    runs = plan(cases, arms, skip)
    in_plan = [a for a in ARMS if any(a in r for r in runs.values())]
    arms = [a for a in arms if a in in_plan] + (["native_now"] if "native_now" in in_plan else [])

    SAMPLER = Sampler(ARGS.sample_ms / 1000.0)
    SAMPLER.start()
    passed = sanity(arms)
    if not passed:
        log("BENCH DONE with no arm")
        return 1
    arms = [a for a in arms if a in passed]
    for name in runs:
        runs[name] = [a for a in runs[name] if a in passed]
    planned = sum(len(r) for r in runs.values())
    environment(arms, cases, planned)
    log("PLAN cases %d arms %s runs of a round %d rounds %d warmup %d" % (len(cases), ",".join(arms), planned, ARGS.rounds, ARGS.warmup))

    for rnd in range(ARGS.warmup + ARGS.rounds):
        log("=== ROUND %d %s" % (rnd, stamp()))
        order = arms[rnd % len(arms):] + arms[:rnd % len(arms)] if arms else []
        if rnd % 2 and len(arms) > 2:
            order.reverse()
        native("fstrim /work", timeout=300)
        for case in cases:
            for arm in order:
                if arm in runs[case["name"]]:
                    run_case(case, arm, rnd)
    log("BENCH DONE")
    return 0


if __name__ == "__main__":
    sys.exit(main())

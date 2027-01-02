#!/usr/bin/env python3
"""The drills of agentrun-sentry-oci: the runtime driven by runc's command line, as root in a census
guest and outside every sentry, where each container is a sentry of its own.

usage: oci_drills.py commands|console|unfinished-create|places|memory-limit|user-namespace|cri-pod

Each check prints "<label>: ok" or "<label>: FAIL (<detail>)", and a FAIL makes the status 1. The last
line of a drill is its own word (OCI_BASIC_DONE of the first), whether or not it passed, so a drill
that stopped early shows as one without it. A drill ends by finding nothing of its containers left: no
process, no mount, no cgroup and no entry of the guest's index of sentries.
"""

import array
import fcntl
import json
import os
import pathlib
import pty
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import time

RUNTIME = pathlib.Path("/sentry/agentrun-sentry-oci")
SENTRY = "agentrun-sentry"
INDEX = pathlib.Path("/run/agentrun-sentry-index")
CGROUPS = pathlib.Path("/sys/fs/cgroup")
MIB = 1 << 20
PATH = "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
# What container managers give a container that asks for nothing.
CAPABILITIES = [
    f"CAP_{name}"
    for name in (
        "CHOWN DAC_OVERRIDE FSETID FOWNER MKNOD NET_RAW SETGID SETUID SETFCAP SETPCAP NET_BIND_SERVICE SYS_CHROOT"
        " KILL AUDIT_WRITE"
    ).split()
]
# The sentry serves these itself.
TREES = [
    {"destination": "/proc", "type": "proc", "source": "proc"},
    {"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755"]},
    {"destination": "/dev/pts", "type": "devpts", "source": "devpts", "options": ["nosuid", "noexec", "ptmxmode=0666"]},
    {"destination": "/sys", "type": "sysfs", "source": "sysfs", "options": ["nosuid", "noexec", "nodev", "ro"]},
]


def until(holds, seconds):
    """Whether `holds` came to hold within `seconds`."""
    end = time.monotonic() + seconds
    while not holds():
        if time.monotonic() > end:
            return False
        time.sleep(0.02)
    return True


def mount(*arguments):
    subprocess.run(["mount", *map(str, arguments)], check=True)


def read(path):
    try:
        return pathlib.Path(path).read_text(errors="replace")
    except OSError:
        return ""


def runs(pid):
    """Whether the process runs: neither gone nor ended and not yet waited for."""
    text = read(f"/proc/{pid}/stat")
    return bool(text) and text.rsplit(")", 1)[1].split()[0] != "Z"


def bind(source, destination, *options):
    return {"destination": destination, "type": "bind", "source": str(source), "options": ["rbind", *options]}


class Drill:
    def __init__(self, name):
        self.failed = False
        self.work = pathlib.Path(tempfile.mkdtemp(prefix="oci-", dir="/var/tmp"))
        self.state = self.work / "state"
        self.group = f"oci-{name}"
        self.areas = [self.state]
        self.made = []
        # A guest whose cgroup hierarchy nobody mounted has one for the time of the drill.
        self.own_cgroups = " /sys/fs/cgroup cgroup2 " not in read("/proc/mounts")
        if self.own_cgroups:
            mount("-t", "cgroup2", "none", CGROUPS)
        # A root with the guest's programs, whose own writes go to a filesystem in memory.
        layers, self.root = self.work / "layers", self.work / "root"
        layers.mkdir()
        self.root.mkdir()
        mount("-t", "tmpfs", "tmpfs", layers)
        (layers / "upper").mkdir()
        (layers / "work").mkdir()
        mount("-t", "overlay", "overlay", "-o", f"lowerdir=/,upperdir={layers}/upper,workdir={layers}/work", self.root)

    def check(self, label, holds, detail=""):
        text = str(detail).strip().replace("\n", " | ")[:400]
        print(f"{label}: ok" if holds else f"{label}: FAIL ({text})", flush=True)
        self.failed |= not holds
        return holds

    def spec(self, arguments, **given):
        """A container of `arguments` on the drill's root, as a container manager would write it."""
        kinds = given.get("namespaces", ["pid", "ipc", "uts", "mount", "network", "cgroup"])
        return {
            "ociVersion": "1.2.0",
            "process": self.process(arguments, **given),
            "root": {"path": str(given.get("root", self.root)), "readonly": given.get("readonly", True)},
            "hostname": given.get("hostname", "drill"),
            "mounts": [*TREES, *given.get("mounts", [])],
            "annotations": given.get("annotations", {}),
            "linux": {
                "namespaces": [kind if isinstance(kind, dict) else {"type": kind} for kind in kinds],
                **given.get("linux", {}),
            },
        }

    def process(self, arguments, **given):
        return {
            "terminal": given.get("terminal", False),
            **({"consoleSize": {"height": 24, "width": 80}} if given.get("terminal") else {}),
            "user": {"uid": 0, "gid": 0},
            "args": arguments,
            "env": [PATH, "HOME=/", "LC_ALL=C"],
            "cwd": given.get("cwd", "/"),
            "noNewPrivileges": True,
            "capabilities": {kind: CAPABILITIES for kind in ("bounding", "effective", "permitted")},
            **given.get("process", {}),
        }

    def command(self, *arguments, runtime=RUNTIME):
        return [str(runtime), "--root", str(self.state), *map(str, arguments)]

    def call(self, *arguments, out=None):
        """One command of the runtime: its status, and what it wrote. A container that a `create` made
        writes to the same file."""
        out = out or self.work / "answer"
        with open(out, "wb") as written:
            done = subprocess.run(
                self.command(*arguments), stdin=subprocess.DEVNULL, stdout=written, stderr=written, timeout=120
            )
        return done.returncode, read(out)

    def bundle(self, name, spec):
        bundle = self.work / f"bundle-{name}"
        bundle.mkdir(exist_ok=True)
        spec["linux"].setdefault("cgroupsPath", f"/{self.group}/{name}")
        (bundle / "config.json").write_text(json.dumps(spec))
        self.made.append(name)
        return bundle

    def said(self, name):
        return read(self.work / f"{name}.out")

    def create(self, name, spec, *options):
        """`create`, whose container writes to `said(name)`: its status and its error."""
        pid_file = self.work / f"{name}.pid"
        return self.call(
            "create", "--bundle", self.bundle(name, spec), "--pid-file", pid_file, *options, name,
            out=self.work / f"{name}.out",
        )  # fmt: skip

    def begin(self, name, spec, runtime=RUNTIME):
        """`create` of a container that will not come to an end by itself, as a process."""
        command = self.command("create", "--bundle", self.bundle(name, spec), name, runtime=runtime)
        with open(self.work / f"{name}.out", "wb") as written:
            return subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=written, stderr=written)

    def started(self, name, spec, *options):
        status, error = self.create(name, spec, *options)
        if not self.check(f"create {name}", status == 0, error):
            return False
        status, error = self.call("start", name)
        return self.check(f"start {name}", status == 0, error)

    def says(self, name, text, seconds=20):
        return self.check(
            f"{name} says `{text}`", until(lambda: text in self.said(name), seconds), self.said(name)[-400:]
        )

    def pid(self, name):
        return int(read(self.work / f"{name}.pid") or 0)

    def record(self, name):
        text = read(self.state / name / "state.json")
        return json.loads(text) if text else None

    def status(self, name):
        code, text = self.call("state", name)
        return json.loads(text)["status"] if code == 0 else f"status {code}: {text}"

    def is_in(self, name, status):
        now = self.status(name)
        return self.check(f"state of {name} is {status}", now == status, now)

    def cgroup(self, name):
        return CGROUPS / self.group / name

    def refused(self, label, answer, text):
        status, error = answer
        self.check(label, status != 0 and text in error, f"status {status}: {error}")

    def ends(self, name):
        status, error = self.call("delete", "--force", name)
        self.check(f"delete {name}", status == 0, error)
        self.nothing_of(name)

    def nothing_of(self, name):
        left = [str(path) for path in (self.state / name, self.cgroup(name)) if path.exists()]
        self.check(f"nothing of {name} is left", not left, left)

    def nothing_left(self):
        processes = []
        for entry in pathlib.Path("/proc").iterdir():
            words = read(entry / "cmdline").split("\0") if entry.name.isdigit() else [""]
            if words[0].rsplit("/", 1)[-1].startswith(SENTRY) and runs(entry.name):
                processes.append(" ".join(words)[:80])
        table = read("/proc/self/mountinfo").splitlines()
        mounts = [line for line in table if any(f" {area}/" in line for area in self.areas)]
        entries = [path.name for path in INDEX.iterdir()] if INDEX.exists() else []
        groups = [str(path) for path in (CGROUPS / self.group).glob("*/")]
        print(f"mounts left: {len(mounts)}")
        self.check("no sentry is left", not processes, processes)
        self.check("no mount, no cgroup and no index entry is left", not (mounts or groups or entries),
                   [*mounts, *groups, *entries])  # fmt: skip

    def close(self):
        for name in self.made:
            if (self.state / name).exists():
                self.call("delete", "--force", name)
        for path in (self.root, self.work / "layers"):
            subprocess.run(["umount", str(path)], check=False)
        if (CGROUPS / self.group).exists():
            (CGROUPS / self.group).rmdir()
        if self.own_cgroups:
            subprocess.run(["umount", str(CGROUPS)], check=False)
        # A mount that stayed holds the guest's own files.
        if f" {self.work}/" not in read("/proc/self/mountinfo"):
            shutil.rmtree(self.work)

    def sleeper(self):
        """A copy of the runtime beside a program that sleeps in the sentry's place, and so never says hello."""
        place = self.work / "sleeper"
        place.mkdir(exist_ok=True)
        shutil.copy2(RUNTIME, place / RUNTIME.name)
        (place / SENTRY).write_text("#!/bin/sh\nexec /bin/sleep 600\n")
        (place / SENTRY).chmod(0o755)
        return place / RUNTIME.name

    def waits_for_its_sentry(self, name):
        """Whether the `create` of `name` started its sentry and waits for the first word of it."""

        def creating():
            record = self.record(name)
            return bool(record) and record["pid"] != 0 and record["init"] == 0

        return self.check(f"the create of {name} waits for its sentry", until(creating, 20), self.record(name))


# ---------------------------------------------------------------- every command

EVERYTHING = r"""
echo "init-start pid=$$"
mkdir /tmp/made; echo "mkdir rc=$?"
echo "host $(hostname) score $(cat /proc/self/oom_score_adj)"
(echo x > /ro/x) 2>/dev/null || echo "ro refused"
echo x > /rw/x && echo "rw written"
echo "one $(cat /one)"
echo "masked $(wc -c < /rw/masked)"
(echo x > /rw/fixed/x) 2>/dev/null || echo "fixed refused"
echo x > /run/x && echo "tmpfs written"
while :; do sleep 0.2; done
"""


def commands(drill):
    ro, rw, one = drill.work / "ro", drill.work / "rw", drill.work / "one"
    ro.mkdir()
    (rw / "fixed").mkdir(parents=True)
    (rw / "masked").write_text("secret")
    one.write_text("file")
    spec = drill.spec(
        ["/bin/bash", "-c", EVERYTHING],
        process={"oomScoreAdj": 500},
        mounts=[
            bind(ro, "/ro", "ro"),
            bind(rw, "/rw"),
            bind(one, "/one", "ro"),
            {"destination": "/run", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "mode=755", "size=4m"]},
        ],
        linux={
            "resources": {
                "memory": {"limit": 128 * MIB},
                "cpu": {"shares": 512, "quota": 50_000, "period": 100_000},
                "pids": {"limit": 512},
            },
            "maskedPaths": ["/rw/masked", "/proc/kcore"],
            "readonlyPaths": ["/rw/fixed"],
            "seccomp": {
                "defaultAction": "SCMP_ACT_ALLOW",
                "architectures": ["SCMP_ARCH_X86_64"],
                "syscalls": [{"names": ["mkdir", "mkdirat"], "action": "SCMP_ACT_ERRNO", "errnoRet": 1}],
            },
        },
    )
    status, error = drill.create("c1", spec)
    pid = drill.pid("c1")
    print(f"create rc={status} pid={pid}")
    if not drill.check("create", status == 0 and runs(pid), error):
        return
    drill.is_in("c1", "created")
    drill.check("no program ran before the start", "init-start" not in drill.said("c1"), drill.said("c1"))
    files = {
        "memory.max": str(128 * MIB),
        "memory.high": str(128 * MIB - 8 * MIB),
        "cpu.max": "50000 100000",
        "cpu.weight": "20",
        "pids.max": "512",
    }
    found = {name: read(drill.cgroup("c1") / name).strip() for name in files}
    drill.check("the cgroup holds the limits", found == files, found)
    status, error = drill.call("start", "c1")
    drill.check("start", status == 0, error)
    drill.is_in("c1", "running")
    drill.refused("a second start is refused", drill.call("start", "c1"), "cannot start a container that is running")
    for text in (
        "init-start pid=1\n", "Operation not permitted", "mkdir rc=1", "host drill score 500", "ro refused",
        "rw written", "one file", "masked 0", "fixed refused", "tmpfs written",
    ):  # fmt: skip
        drill.says("c1", text)
    print(next((line for line in drill.said("c1").splitlines() if line.startswith("init-start")), ""))

    def program(name, script):
        path = drill.work / f"{name}.json"
        path.write_text(json.dumps(drill.process(["/bin/bash", "-c", script])))
        return path

    status, text = drill.call("exec", "--process", program("seven", "echo in; exit 7"), "c1")
    print(f"exec rc={status}")
    drill.check("exec answers the program's status and its output", (status, text) == (7, "in\n"), f"{status}: {text}")
    drill.refused("exec takes no command as words", drill.call("exec", "c1", "sh"), "")
    waits = program("waits", "trap 'echo got-term; exit 0' TERM; echo up; while :; do sleep 0.1; done")
    written, proxy_file = drill.work / "waits.out", drill.work / "waits.pid"
    status, text = drill.call("exec", "--detach", "--pid-file", proxy_file, "--process", waits, "c1", out=written)
    proxy = int(read(proxy_file) or 0)
    drill.check("exec --detach answers at once", status == 0 and runs(proxy), f"{status}: {text}")
    until(lambda: "up" in read(written), 10)
    os.kill(proxy, signal.SIGTERM)
    drill.check("a signal to the exec's process reaches the program", until(lambda: "got-term" in read(written), 10),
                read(written))  # fmt: skip
    drill.check("and the process ends with it", until(lambda: not runs(proxy), 10))

    status, error = drill.call("pause", "c1")
    drill.check("pause", status == 0, error)
    drill.is_in("c1", "paused")
    drill.refused("exec in a paused container is refused", drill.call("exec", "--process", waits, "c1"), "paused")
    status, error = drill.call("resume", "c1")
    drill.check("resume", status == 0, error)
    drill.is_in("c1", "running")

    resources = drill.work / "resources.json"
    resources.write_text(json.dumps({"memory": {"limit": 192 * MIB}, "cpu": {"quota": -1, "period": 100_000}}))
    status, error = drill.call("update", "--resources", resources, "c1")
    found = [read(drill.cgroup("c1") / name).strip() for name in ("memory.max", "memory.high", "cpu.max")]
    wanted = [str(192 * MIB), str(180 * MIB), "max 100000"]
    drill.check("update changes the limits", status == 0 and found == wanted, f"{status}: {error} {found}")
    status, text = drill.call("list", "--format", "json")
    listed = [(one["id"], one["status"], one["pid"]) for one in json.loads(text)] if status == 0 else text
    drill.check("list names the container", listed == [("c1", "running", pid)], listed)
    status, text = drill.call("ps", "--format", "json", "c1")
    drill.check("ps names the container's process", status == 0 and pid in json.loads(text), text)
    drill.refused("delete of a running container is refused", drill.call("delete", "c1"), "is not stopped: running")

    status, error = drill.call("kill", "c1", "KILL")
    drill.check("kill KILL", status == 0, error)
    until(lambda: drill.status("c1") == "stopped", 10)
    drill.is_in("c1", "stopped")
    status, error = drill.call("delete", "c1")
    drill.check("delete", status == 0, error)
    drill.nothing_of("c1")

    hooked = drill.spec(["/bin/true"])
    hooked["hooks"] = {"prestart": [{"path": "/bin/true"}]}
    drill.refused("a create with hooks is refused", drill.create("c2", hooked), "hooks.")
    drill.nothing_of("c2")


# ---------------------------------------------------------------- the console

SIZES = "trap 'stty size' WINCH; echo up; stty size; while :; do sleep 0.1; done"


class Terminal:
    """The end of a container's terminal that its manager holds, as the runtime sends it."""

    def __init__(self, path):
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(path))
        self.listener.listen(1)
        self.listener.settimeout(20)
        self.master, self.seen = None, b""

    def take(self):
        stream, _ = self.listener.accept()
        data, control, _, _ = stream.recvmsg(64, socket.CMSG_SPACE(4))
        fds = array.array("i")
        for level, kind, content in control:
            if (level, kind) == (socket.SOL_SOCKET, socket.SCM_RIGHTS):
                fds.frombytes(content[: len(content) - len(content) % fds.itemsize])
        self.master = fds[0]
        return data

    def resize(self, rows, columns):
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))

    def shows(self, text, seconds=10):
        end = time.monotonic() + seconds
        while text not in self.seen and time.monotonic() < end:
            if select.select([self.master], [], [], 0.2)[0]:
                try:
                    self.seen += os.read(self.master, 4096)
                except OSError:
                    break
        held = text in self.seen
        self.seen = self.seen.split(text, 1)[1] if held else self.seen
        return held


def sizes(drill, who, terminal):
    shown = [terminal.shows(b"24 80")]
    for rows, columns in ((40, 120), (50, 132)):
        terminal.resize(rows, columns)
        shown.append(terminal.shows(f"{rows} {columns}".encode()))
    return drill.check(f"{who} reads back each size of its terminal", all(shown), f"{shown} {terminal.seen!r}")


def console(drill):
    terminal = Terminal(drill.work / "console")
    spec = drill.spec(["/bin/bash", "-c", SIZES], terminal=True)
    drill.refused("a terminal without a console socket is refused", drill.create("c0", spec), "")
    drill.nothing_of("c0")
    if not drill.started("c1", spec, "--console-socket", drill.work / "console"):
        return
    drill.check("the terminal comes with runc's word", terminal.take() == b"/dev/ptmx")
    held = sizes(drill, "the container", terminal)

    second = Terminal(drill.work / "second")
    process = drill.work / "exec.json"
    process.write_text(json.dumps(drill.process(["/bin/bash", "-c", SIZES], terminal=True)))
    status, error = drill.call(
        "exec", "--detach", "--console-socket", drill.work / "second", "--process", process, "c1"
    )
    if drill.check("exec with a terminal", status == 0, error):
        second.take()
        held &= sizes(drill, "the exec's program", second)
    if held:
        print("RESIZE_OK")
    drill.ends("c1")


# ---------------------------------------------------------------- an unfinished create

STAYS = ["/bin/bash", "-c", "echo up; while :; do sleep 0.2; done"]


def unfinished_create(drill):
    if drill.started("c1", drill.spec(STAYS)) and drill.says("c1", "up"):
        drill.call("pause", "c1")
        drill.refused("a signal to a paused container is refused", drill.call("kill", "c1", "TERM"), "that is paused")
        killing = subprocess.Popen(drill.command("kill", "c1", "KILL"), stdin=subprocess.DEVNULL)
        drill.ends("c1")
        drill.check("the kill beside the delete ends", until(lambda: killing.poll() is not None, 10))

    # A create joins its container's cgroup before it starts the sentry: one that is frozen holds it there.
    frozen = CGROUPS / "oci-frozen"
    frozen.mkdir()
    (frozen / "cgroup.freeze").write_text("1")
    spec = drill.spec(STAYS, linux={"cgroupsPath": "/oci-frozen/c2"})
    creating = drill.begin("c2", spec)
    joined = until(lambda: str(creating.pid) in read(frozen / "c2/cgroup.procs").split(), 20)
    record = drill.record("c2")
    drill.check("a create stands at its cgroup, before its sentry", joined and record and record["pid"] == 0, record)
    creating.kill()
    creating.wait(20)
    status, error = drill.call("delete", "c2")
    drill.check("delete clears a create killed at its cgroup", status == 0 and not (frozen / "c2").exists(), error)
    drill.nothing_of("c2")
    frozen.rmdir()

    creating = drill.begin("c3", drill.spec(STAYS), runtime=drill.sleeper())
    drill.waits_for_its_sentry("c3")
    sentry = (drill.record("c3") or {"pid": 0})["pid"]
    creating.kill()
    creating.wait(20)
    drill.check("its sentry outlives the create", runs(sentry), sentry)
    status, error = drill.call("delete", "c3")
    drill.check("delete ends the sentry of a create that was killed", status == 0 and not runs(sentry), error)
    drill.nothing_of("c3")

    # Killed between the start of its sentry and the record of its PID: the cgroup alone holds it.
    group, place = drill.cgroup("c4"), drill.state / "c4"
    group.mkdir(parents=True)
    place.mkdir(mode=0o700)
    (place / "state.json").write_text(json.dumps({**(record or {}), "id": "c4", "cgroup": str(group)}))
    sentry = subprocess.Popen(["/bin/sleep", "600"])
    (group / "cgroup.procs").write_text(str(sentry.pid))
    status, error = drill.call("delete", "c4")
    drill.check("delete ends what a create without a recorded PID left in its cgroup",
                status == 0 and until(lambda: sentry.poll() is not None, 10), error)  # fmt: skip
    drill.nothing_of("c4")

    for name, options, wanted in (("c5", ["--force"], 0), ("c6", [], 1)):
        (drill.state / name).mkdir(mode=0o700)
        status, error = drill.call("delete", *options, name)
        drill.check(f"delete {' '.join(options)} of a directory with no record answers {wanted}", status == wanted, error)
        drill.nothing_of(name)


# ---------------------------------------------------------------- places, and a create that waits

ACCOUNT = "secrets/kubernetes.io/serviceaccount"
WHERE = 'echo "at $(pwd -P) $(stat -c "%u %g %a" .)"; '


def places(drill):
    root = drill.work / "bound"
    root.mkdir()
    mount("--bind", drill.root, root)
    if not (drill.root / "var/run").is_symlink():
        shutil.rmtree(drill.root / "var/run", ignore_errors=True)
        (drill.root / "var/run").symlink_to("/run")
    (drill.root / "a-file").write_text("")
    account, volume = drill.work / "account", drill.work / "volume"
    account.mkdir()
    (account / "token").write_text("the-token\n")
    volume.mkdir()

    def container(script, **given):
        return drill.spec(["/bin/bash", "-c", WHERE + script], root=root, **given)

    try:
        if drill.started("c1", container("", cwd="/made/deeper/app")):
            drill.says("c1", "at /made/deeper/app 0 0 755")
        reads = "".join(f"echo {base} $(cat {base}/{ACCOUNT}/token); " for base in ("/var/run", "/run"))
        if drill.started("c2", container(reads, mounts=[bind(account, f"/var/run/{ACCOUNT}", "ro")])):
            drill.says("c2", "/var/run the-token")
            drill.says("c2", "\n/run the-token")
        if drill.started("c3", container("", cwd="/vol/sub/app", mounts=[bind(volume, "/vol")])):
            drill.says("c3", "at /vol/sub/app 0 0 755")
            drill.check("the working directory is made in the volume", (volume / "sub/app").is_dir())
        answer = drill.create("c4", container("", cwd="/a-file"))
        drill.refused("a working directory that is a file", answer, "Not a directory")
        drill.nothing_of("c4")
        if drill.started("c5", container("", cwd="/var/run/app")):
            drill.says("c5", "at /run/app 0 0 755")
        for name in ("c1", "c2", "c3", "c5"):
            drill.ends(name)

        runtime = drill.sleeper()
        for name, command in (("c6", ["kill", "c6", "KILL"]), ("c7", ["delete", "--force", "c7"])):
            creating = drill.begin(name, drill.spec(STAYS), runtime=runtime)
            drill.waits_for_its_sentry(name)
            asked = time.monotonic()
            status, error = drill.call(*command)
            took = time.monotonic() - asked
            drill.check(f"{command[0]} beside a create that waits answers at once", status == 0 and took < 1,
                        f"{took:.3f} s, status {status}: {error}")  # fmt: skip
            failed = until(lambda: creating.poll() is not None, 20)
            drill.check("and the create fails", failed and creating.returncode != 0, drill.said(name))
            drill.nothing_of(name)
    finally:
        subprocess.run(["umount", str(root)], check=False)


# ---------------------------------------------------------------- a memory limit

TAKES = r"""
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
    size_t step = strtoul(argv[1], 0, 10) << 20, total = strtoul(argv[2], 0, 10) << 20;
    for (size_t held = 0; held < total; held += step) {
        char *more = malloc(step);
        if (!more) return 3;
        memset(more, 1, step);
        usleep(20000);
    }
    for (;;) pause();
}
"""


def memory_limit(drill):
    load = drill.work / "load"
    load.mkdir()
    (load / "takes.c").write_text(TAKES)
    subprocess.run(["gcc", "-O1", "-fno-builtin", "-o", str(load / "takes"), str(load / "takes.c")], check=True)
    shutil.copy2(load / "takes", load / "holds")
    with open(load / "file", "wb") as file:
        for _ in range(96):
            file.write(os.urandom(MIB))
        file.flush()
        os.fsync(file.fileno())
    stays = "while :; do sleep 0.5; done"
    churn = "(while :; do cat /load/file > /dev/null; done) & "
    cases = [
        ("one allocator", 128, f"/load/takes 8 512 & {stays}", [("takes", "wall")]),
        ("four allocators", 128, f"for i in 1 2 3 4; do /load/takes 32 256 & done; {stays}", [("takes", "wall")] * 4),
        ("a holder beside reads", 160, f"/load/holds 100 100 & sleep 3; {churn}{stays}", [("holds", "churn")]),
        ("tail of /dev/zero", 128, f"tail /dev/zero & {stays}", [("tail", "wall")]),
    ]
    killed = lambda: [line for line in kernel_log() if "Out of memory" in line or "oom-kill" in line]
    before = killed()
    for number, (what, limit, script, wanted) in enumerate(cases, 1):
        name = f"c{number}"
        pathlib.Path("/proc/sys/vm/drop_caches").write_text("3")
        spec = drill.spec(
            ["/bin/bash", "-c", f"echo up; {script}"],
            mounts=[bind(load, "/load", "ro")],
            linux={"resources": {"memory": {"limit": limit * MIB}}},
        )
        if not drill.started(name, spec):
            continue

        def ends():
            lines = [line for line in read(drill.state / name / "sentry.log").splitlines() if '"memory end"' in line]
            return [(one["comm"], one["cause"]) for one in map(json.loads, lines)]

        until(lambda: len(ends()) >= len(wanted), 60)
        # One end too many would come right after.
        time.sleep(3)
        drill.check(f"{what}: each process that it should end, and no other", ends() == wanted, ends())
        drill.is_in(name, "running")
        events = dict(line.split() for line in read(drill.cgroup(name) / "memory.events").splitlines())
        drill.check(f"{what}: the kernel ended nothing", events.get("oom_kill") == "0", events)
        if number < 3:
            drill.check(f"{what}: the hard limit was never met", events.get("max") == "0", events)
        drill.ends(name)
    drill.check("the kernel's log tells of no end for memory", killed() == before, killed())


def kernel_log():
    return subprocess.run(["dmesg"], capture_output=True, text=True, errors="replace").stdout.splitlines()


# ---------------------------------------------------------------- a user namespace

SERVES = r"""
import os, socket, struct
listener = socket.socket(); listener.bind(("0.0.0.0", 80)); print("bound 80", flush=True)
echo = struct.pack("!BBHHH", 8, 0, 0, 0, 1) + b"drill"
ping = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_ICMP); ping.settimeout(5)
ping.sendto(echo, ("127.0.0.1", 0))
print("pinged" if ping.recv(64)[8:] == b"drill" else "another answer", flush=True)
"""


def map_of(size, first=100_000):
    line = [{"containerID": 0, "hostID": first, "size": size}]
    return {"uidMappings": line, "gidMappings": line}


def user_namespace(drill):
    whole = map_of(65_536)
    kinds = ["pid", "mount", "network", "ipc", "uts"]
    files = drill.work / "files"
    files.mkdir()
    (files / "owned").write_text("owned")
    os.chown(files / "owned", 1234, 1234)
    (files / "one").write_text("one file")
    (drill.root / "serves.py").write_text(SERVES)
    reads = (
        "python3 /serves.py; echo through $(stat -c '%u %g' /mapped/owned); "
        "echo plain $(stat -c '%u %g' /plain/owned); cat /one; "
    )
    spec = drill.spec(
        ["/bin/bash", "-c", reads],
        namespaces=[*kinds, "user"],
        linux=whole,
        mounts=[bind(files, "/mapped", "idmap"), bind(files, "/plain"), bind(files / "one", "/one", "ro")],
    )
    if drill.started("c1", spec):
        for text in ("bound 80", "pinged", "through 1234 1234", "plain 65534 65534", "one file"):
            drill.says("c1", text)
        drill.ends("c1")

    # A namespace that another process made, as each container of a pod meets its pod's.
    holder = subprocess.Popen(["unshare", "--user", "/bin/sleep", "600"])
    own = os.readlink("/proc/self/ns/user")
    try:
        until(lambda: os.readlink(f"/proc/{holder.pid}/ns/user") != own, 10)
        for kind in ("uid", "gid"):
            pathlib.Path(f"/proc/{holder.pid}/{kind}_map").write_text("0 100000 65536\n")
        joined = [*kinds, {"type": "user", "path": f"/proc/{holder.pid}/ns/user"}]
        for name, maps in (("c2", whole), ("c3", {})):
            if drill.started(name, drill.spec(["/bin/bash", "-c", "echo joined as $(id -u)"], namespaces=joined, linux=maps)):
                drill.says(name, "joined as 0")
                drill.ends(name)
        answer = drill.create("c4", drill.spec(STAYS, namespaces=joined, linux=map_of(65_536, 300_000)))
        drill.refused("other maps than the joined namespace's are refused", answer, "has other maps than")
        drill.nothing_of("c4")
    finally:
        holder.kill()
        holder.wait()

    answer = drill.create("c5", drill.spec(STAYS, namespaces=[*kinds, "user"], linux=map_of(65_533)))
    drill.refused("maps without the sentry's own ID are refused", answer, "65533")
    drill.nothing_of("c5")

    sandbox = {"io.kubernetes.cri.container-type": "sandbox"}
    pod = drill.spec(["/pause"], namespaces=[*kinds, "user"], linux=whole, annotations=sandbox, hostname="the-pod")
    if drill.started("pod", pod):
        keeper = drill.pid("pod")
        shared = {"network": "net", "ipc": "ipc", "uts": "uts", "user": "user"}
        spaces = [{"type": kind, "path": f"/proc/{keeper}/ns/{name}"} for kind, name in shared.items()]
        app = drill.spec(
            ["/bin/bash", "-c", "echo in $(hostname); python3 /serves.py"],
            namespaces=["pid", "mount", *spaces],
            linux=whole,
            hostname="",
        )
        if drill.started("app", app):
            for text in ("in the-pod", "bound 80", "pinged"):
                drill.says("app", text)
            drill.ends("app")
        process = drill.work / "exec.json"
        process.write_text(json.dumps(drill.process(["/bin/true"])))
        drill.refused("an exec in the keeper is refused", drill.call("exec", "--process", process, "pod"), "sandbox container")
        status, error = drill.call("kill", "pod", "TERM")
        drill.check("the keeper ends at SIGTERM", status == 0 and until(lambda: drill.status("pod") == "stopped", 10), error)
        drill.ends("pod")


# ---------------------------------------------------------------- a pod of the container runtime interface

ASSETS = pathlib.Path("/sentry/files/oci-assets.tar")
SOCKET = "/run/containerd/containerd.sock"
STORE = pathlib.Path("/var/lib/containerd")
POD_GROUP = "kubepods/besteffort/podpod-uid-1"
RESOLVER = pathlib.Path("/etc/resolv.conf")
PAUSE, ALPINE = "registry.k8s.io/pause:3.10", "docker.io/library/alpine:3.20"
CONTAINERD = f"""
version = 3
root = "{STORE}"
state = "/run/containerd"
[grpc]
  address = "{SOCKET}"
[plugins.'io.containerd.cri.v1.images'.pinned_images]
  sandbox = "{PAUSE}"
[plugins.'io.containerd.cri.v1.runtime'.containerd]
  default_runtime_name = "sentry"
[plugins.'io.containerd.cri.v1.runtime'.containerd.runtimes.sentry]
  runtime_type = "io.containerd.runc.v2"
[plugins.'io.containerd.cri.v1.runtime'.containerd.runtimes.sentry.options]
  BinaryName = "{RUNTIME}"
  SystemdCgroup = false
"""
NETWORK = {
    "cniVersion": "1.0.0",
    "name": "drill",
    "plugins": [
        {
            "type": "bridge",
            "bridge": "cni0",
            "isGateway": True,
            "ipMasq": False,
            "ipam": {
                "type": "host-local",
                "ranges": [[{"subnet": "10.88.0.0/16"}]],
                "routes": [{"dst": "0.0.0.0/0"}],
            },
        },
        {"type": "portmap", "capabilities": {"portMappings": True}},
    ],
}
APPLICATION = r"""
echo "app-start pid=$$"; id; hostname; ip -4 addr show eth0 | grep inet; head -2 /etc/resolv.conf
grep -E '^(Seccomp|NoNewPrivs|CapBnd):' /proc/self/status
trap 'echo got-term; exit 0' TERM
while :; do sleep 0.2; done
"""


def cri_pod(drill):
    if not ASSETS.exists():
        drill.check("the drill has its archive", False, f"no {ASSETS}; run.sh --oci-assets gives it")
        return
    assets, logs = drill.work / "assets", drill.work / "logs"
    assets.mkdir()
    logs.mkdir()
    subprocess.run(["tar", "-xf", str(ASSETS), "-C", str(assets)], check=True)
    plugins, networks = pathlib.Path("/opt/cni/bin"), pathlib.Path("/etc/cni/net.d")
    for place in (plugins, networks, STORE):
        place.mkdir(parents=True, exist_ok=True)
    for plugin in (assets / "cni").iterdir():
        shutil.copy2(plugin, plugins / plugin.name)
    (networks / "10-drill.conflist").write_text(json.dumps(NETWORK))
    mount("-t", "tmpfs", "-o", "size=1g", "tmpfs", STORE)
    configuration = drill.work / "containerd.toml"
    configuration.write_text(CONTAINERD)
    environment = {**os.environ, "PATH": f"{assets}/bin:{os.environ['PATH']}"}
    drill.areas.append(pathlib.Path("/run/containerd"))
    # containerd gives each pod a copy of the host's file: a guest with none has one for the drill.
    written, kept = not RESOLVER.is_file(), None
    if written:
        if RESOLVER.is_symlink():
            kept = drill.work / "resolv.conf.link"
            RESOLVER.rename(kept)
        RESOLVER.write_text("nameserver 10.88.0.1\nsearch drill.local\n")
    with open(drill.work / "containerd.log", "wb") as log:
        daemon = subprocess.Popen(
            [str(assets / "bin/containerd"), "--config", str(configuration)], env=environment, stdout=log, stderr=log
        )
    try:
        pod_life(drill, assets, logs, environment)
    finally:
        daemon.terminate()
        daemon.wait(20)
        if drill.failed:
            print("\n".join(read(drill.work / "containerd.log").splitlines()[-25:]))
        subprocess.run(["umount", str(STORE)], check=False)
        subprocess.run(["ip", "link", "delete", "cni0"], check=False, stderr=subprocess.DEVNULL)
        if written:
            RESOLVER.unlink()
        if kept:
            kept.rename(RESOLVER)
        # The pod's own cgroup is its manager's, who removes it after the pod.
        for group in (POD_GROUP, "kubepods/besteffort", "kubepods"):
            if (CGROUPS / group).is_dir():
                (CGROUPS / group).rmdir()


def pod_life(drill, assets, logs, environment):
    def tool(name, *arguments, seconds=60):
        done = subprocess.run(
            [str(assets / "bin" / name), *map(str, arguments)],
            env=environment, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=seconds,
        )  # fmt: skip
        # What it printed; with a failure what it said of it too. crictl warns on its error stream
        # of the configuration it misses, which is no part of an answer.
        said = done.stdout if done.returncode == 0 else done.stdout + done.stderr
        return done.returncode, said.strip()

    ends = ["--runtime-endpoint", f"unix://{SOCKET}", "--image-endpoint", f"unix://{SOCKET}", "--timeout", "30s"]

    def crictl(*arguments):
        return tool("crictl", *ends, *arguments)

    def step(label, *arguments):
        """A command of the pod's manager that must pass: what it printed."""
        asked = time.monotonic()
        status, text = crictl(*arguments)
        print(f"{label} rc={status} {(time.monotonic() - asked) * 1000:.0f} ms")
        return text.splitlines()[-1] if drill.check(label, status == 0, text) and text else ""

    def state(what, name):
        status, text = crictl(what, name)
        return json.loads(text) if status == 0 else {}

    if not drill.check("containerd answers", until(lambda: tool("ctr", "--address", SOCKET, "version")[0] == 0, 10)):
        return
    for archive in sorted((assets / "images").iterdir()):
        status, text = tool("ctr", "--address", SOCKET, "-n", "k8s.io", "images", "import", archive)
        drill.check(f"import {archive.name}", status == 0, text)
    until(lambda: len(crictl("images", "--quiet")[1].split()) >= 2, 10)

    sandbox = {
        "metadata": {"name": "web", "namespace": "default", "uid": "pod-uid-1", "attempt": 0},
        "hostname": "web-pod",
        "log_directory": str(logs),
        "linux": {"cgroup_parent": f"/{POD_GROUP}", "security_context": {"namespace_options": {"pid": 1}}},
    }
    own = {"namespace_options": {"pid": 1}, "seccomp": {"profile_type": 0}}
    resources = {
        "memory_limit_in_bytes": 128 * MIB, "cpu_shares": 512, "cpu_quota": 50_000, "cpu_period": 100_000,
    }  # fmt: skip
    application = {
        "metadata": {"name": "app"},
        "image": {"image": ALPINE},
        "command": ["/bin/sh", "-c", APPLICATION],
        "log_path": "app.log",
        "linux": {"resources": resources, "security_context": own},
    }
    keeper = {
        "metadata": {"name": "keeper"},
        "image": {"image": PAUSE},
        "command": ["/pause"],
        "log_path": "keeper.log",
        "linux": {"security_context": {"namespace_options": {"pid": 1}}},
    }
    files = {}
    for name, given in (("pod", sandbox), ("app", application), ("keeper", keeper)):
        files[name] = drill.work / f"{name}.json"
        files[name].write_text(json.dumps(given))

    def in_the_pod(pod):
        seen = state("inspectp", pod)
        drill.check("the pod is ready", seen.get("status", {}).get("state") == "SANDBOX_READY", seen)
        print(seen.get("status", {}).get("state"))
        first = seen.get("info", {}).get("pid", 0)
        drill.check("the sandbox runs the keeper alone", "__keeper" in read(f"/proc/{first}/cmdline"),
                    read(f"/proc/{first}/cmdline"))  # fmt: skip

        app = step("create", "create", pod, files["app"], files["pod"])
        if app and (step("start", "start", app) or True):
            wanted = ["app-start pid=1", "uid=0(root)", "web-pod", "inet 10.88.", "NoNewPrivs:", "Seccomp:\t2"]
            said = lambda: crictl("logs", app)[1]
            until(lambda: all(text in said() for text in wanted), 20)
            text = said()
            print(text)
            for want in wanted:
                drill.check(f"the log holds `{want.strip()}`", want in text, text)
            for label, options in (("exec", []), ("exec --sync", ["--sync"])):
                status, text = crictl("exec", *options, app, "sh", "-c", "echo in; exit 3")
                print(f"{label}: {text.splitlines()[-1] if text else ''}")
                drill.check(f"{label} tells of the status 3", status != 0 and "in" in text.split() and "3" in text, text)
            typed = typed_in(drill, [str(assets / "bin/crictl"), *ends, "exec", "-i", "-t", app, "sh"], environment)
            drill.check("exec -i -t is a terminal", "at /dev/pts/" in typed and "sum 42" in typed, typed)
            numbers = lambda: (state_of_stats(crictl("stats", "--output", "json", "--id", app)[1]) or {})
            until(lambda: numbers().get("memory"), 15)
            drill.check("stats answers", bool(numbers().get("memory")), numbers())
            found = {
                name: read(CGROUPS / POD_GROUP / app / name).strip()
                for name in ("memory.max", "memory.high", "cpu.max", "cpu.weight")
            }
            limits = {
                "memory.max": str(128 * MIB), "memory.high": str(120 * MIB), "cpu.max": "50000 100000", "cpu.weight": "20",
            }  # fmt: skip
            drill.check("the container's cgroup holds the limits", found == limits, found)
            step("stop", "stop", "--timeout", "5", app)
            drill.check("the container got SIGTERM", "got-term" in said(), said())
            code = state("inspect", app).get("status", {}).get("exitCode")
            drill.check("and ended by itself", code == 0, code)
            step("rm", "rm", app)

        second = step("create of /pause", "create", pod, files["keeper"], files["pod"])
        if second:
            step("start of /pause", "start", second)
            running = state("inspect", second).get("status", {}).get("state")
            drill.check("/pause runs", running == "CONTAINER_RUNNING", running)
            step("stop of /pause", "stop", "--timeout", "5", second)
            step("rm of /pause", "rm", second)
    pod = step("runp", "runp", files["pod"])
    if not pod:
        return
    # The pod goes whatever happened in it: a pod left holds its cgroup.
    try:
        in_the_pod(pod)
    finally:
        step("stopp", "stopp", pod)
        step("rmp", "rmp", pod)
    records = pathlib.Path("/run/containerd/runc/k8s.io")
    left = [path.name for path in records.iterdir()] if records.exists() else []
    left += [str(path) for path in (CGROUPS / POD_GROUP).glob("*/")]
    print(f"teardown rc={1 if left else 0}")
    drill.check("no record and no cgroup of a container is left", not left, left)


def state_of_stats(text):
    try:
        one = json.loads(text)["stats"][0]
        return {"memory": int(one["memory"]["workingSetBytes"]["value"]), "cpu": one["cpu"]}
    except (ValueError, KeyError, IndexError, TypeError):
        return None


def typed_in(drill, command, environment):
    """What a shell on a terminal shows for lines that are typed to it."""
    ours, theirs = pty.openpty()
    shell = subprocess.Popen(command, env=environment, stdin=theirs, stdout=theirs, stderr=theirs, start_new_session=True)
    os.close(theirs)
    seen, end = b"", time.monotonic() + 20
    os.write(ours, b"echo at $(tty); echo sum $((40 + 2)); exit\n")
    while time.monotonic() < end and not (shell.poll() is not None and not select.select([ours], [], [], 0)[0]):
        if select.select([ours], [], [], 0.2)[0]:
            try:
                seen += os.read(ours, 4096)
            except OSError:
                break
    shell.kill()
    shell.wait()
    os.close(ours)
    return seen.decode(errors="replace")


DRILLS = {
    "commands": (commands, "OCI_BASIC_DONE"),
    "console": (console, "OCI_CONSOLE_DONE"),
    "unfinished-create": (unfinished_create, "OCI_UNFINISHED_DONE"),
    "places": (places, "OCI_PLACES_DONE"),
    "memory-limit": (memory_limit, "OCI_MEMORY_DONE"),
    "user-namespace": (user_namespace, "OCI_USERNS_DONE"),
    "cri-pod": (cri_pod, "K8S_POD_DONE"),
}


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in DRILLS:
        sys.exit(__doc__)
    if not os.access(RUNTIME, os.X_OK):
        sys.exit(f"refused: no {RUNTIME}; the census needs run.sh --oci")
    run, last = DRILLS[sys.argv[1]]
    drill = Drill(sys.argv[1])
    try:
        run(drill)
        drill.nothing_left()
    except Exception as error:  # the drill failed in a way that no check of its own names
        drill.check("the drill came to its end", False, f"{type(error).__name__}: {error}")
    finally:
        drill.close()
        print(last, flush=True)
    sys.exit(1 if drill.failed else 0)


if __name__ == "__main__":
    main()

"""The SDK's daemon in the guest when it fails, and while nobody talks to it: it is ended, stopped and held from
inside the guest, and the sandbox serves the SDK again without a call for it."""

import http.client
import os
import secrets
import ssl
import time

from e2b import CommandExitException, Sandbox

import target
from target import check, equal, eventually, needs, raises

# The life of a short ticket, and how far past it a cell of the default configuration takes one.
TICKET_SECS, SKEW_SECS = 5, 30

# The cgroup that holds the daemon and what it starts.
GROUP = "/sys/fs/cgroup/user/sdk"

# The daemon's process: the one of its name whose program is the daemon's.
DAEMON = 'daemon() { for p in /proc/[0-9]*; do if [ "$(cat $p/comm 2>/dev/null)" = envd ]; then echo ${p#/proc/}; fi; done; }'

# Runs the text that follows on after its command has answered, outside the daemon's cgroup: a process inside
# keeps the daemon awake.
BESIDE = "echo $BASHPID > /sys/fs/cgroup/user/cgroup.procs; "


def root(sbx, cmd, **options):
    return sbx.commands.run(cmd, user="root", **options).stdout.strip()


def beside(sbx, script):
    """Starts `script` as root in the guest, beside the daemon; answers when it runs."""
    root(sbx, f"{DAEMON}; ({BESIDE}{script}) </dev/null >/dev/null 2>&1 &")


def works(sbx):
    """Whether the SDK runs a command in the sandbox."""
    try:
        return sbx.commands.run("echo works", user=target.USER, timeout=5, request_timeout=5).stdout == "works\n"
    except Exception:  # noqa: BLE001
        return False


def daemon_of(sbx):
    return root(sbx, f"{DAEMON}; daemon")


def replaced(sbx, before, secs, what):
    """The daemon of the sandbox is another than `before` within `secs`, and the SDK works; answers the seconds."""
    started = time.monotonic()

    def another():
        return works(sbx) and daemon_of(sbx) != before

    check(eventually(another, secs, 0.1), f"{what}: the SDK did not work again within {secs} s")
    return time.monotonic() - started


def case_a_daemon_that_ends_is_replaced():
    sbx = target.create(envs={"KEPT": "kept"})
    sbx.files.write("/tmp/kept", "kept")
    beside(sbx, "exec sleep 987654")
    others = 'for p in /proc/[0-9]*; do case "$(tr "\\0" " " < $p/cmdline 2>/dev/null)" in "sleep 987654 "*) echo ${p#/proc/};; esac; done'
    sleeper, before = root(sbx, others), daemon_of(sbx)
    check(sleeper and before, f"no process beside the daemon ({sleeper!r}) or no daemon ({before!r})")
    # A command whose reader waits, as the daemon ends: its stream ends too, with an error and not with a result.
    handle = sbx.commands.run("sleep 1000", background=True, user=target.USER)
    beside(sbx, "sleep 0.3; kill -9 $(daemon)")
    error = raises(Exception, handle.wait)
    check(not isinstance(error, CommandExitException), f"the cut command answered a result: {error!r}")
    took = replaced(sbx, before, 10, "after its end")
    equal(sbx.commands.run('echo "$KEPT"', user=target.USER).stdout, "kept\n", "a variable of the create")
    equal(sbx.files.read("/tmp/kept"), "kept", "a file")
    equal(root(sbx, others), sleeper, "the process beside the daemon")
    check(sbx.is_running(), "is_running() answers false")
    return f"after {took:.1f} s"


def case_a_daemon_that_hangs_is_replaced():
    sbx = target.create()
    before = daemon_of(sbx)
    beside(sbx, "sleep 0.3; kill -STOP $(daemon)")
    time.sleep(1)
    check(not works(sbx), "the daemon was not stopped: the case proves nothing")
    # Three checks 10 s apart fail, then it is given 10 s to end by itself.
    return f"after {replaced(sbx, before, 75, 'after it hung'):.0f} s"


def case_a_daemon_nobody_talks_to_rests():
    sbx = target.create()
    look = f"for i in $(seq 200); do cat {GROUP}/cgroup.events; echo $(date +%s%N); sleep 0.1; done > /tmp/rest"
    beside(sbx, look)
    time.sleep(9)
    started = time.monotonic()
    log = sbx.files.read("/tmp/rest").split("\n")
    took = time.monotonic() - started
    check("frozen 0" in log, f"the daemon was never awake: {log[:6]}")
    check("frozen 1" in log, "the daemon never came to rest")
    # A command that runs on in the guest keeps it awake: its output has to be taken.
    handle = sbx.commands.run("sleep 600", background=True, user=target.USER)
    handle.disconnect()
    beside(sbx, look)
    time.sleep(9)
    check("frozen 1" not in sbx.files.read("/tmp/rest").split("\n"), "the daemon rested beside a command of its own")
    check(sbx.commands.kill(handle.pid), "the command had ended")
    return f"the call that woke it took {took * 1000:.0f} ms"


def case_a_daemon_that_ends_at_rest_is_replaced():
    sbx = target.create()
    before = daemon_of(sbx)
    beside(sbx, f"until grep -q 'frozen 1' {GROUP}/cgroup.events; do sleep 0.1; done; kill -9 $(daemon); : > /tmp/killed")
    time.sleep(9)
    took = replaced(sbx, before, 10, "after its end at rest")
    equal(root(sbx, "test -e /tmp/killed && echo yes"), "yes", "whether it ended at rest")
    return f"after {took:.1f} s"


@needs("native-api")
def case_a_ticket_ends_at_its_time():
    sbx = target.create()
    size = 256 << 20
    root(sbx, f"truncate -s {size} /tmp/large && chmod 644 /tmp/large")
    status, ticket = target.native("POST", f"/v1/sandboxes/{sbx.sandbox_id}/ingress", {"port": 49983, "ttl_secs": TICKET_SECS})
    equal(status, 200, "the native ingress ticket's status")
    host, path = sbx.get_host(49983), "/files?path=/tmp/large&username=root"
    headers = {"X-Access-Token": ticket["ticket"]}
    context = ssl.create_default_context(cafile=os.environ["SSL_CERT_FILE"])
    connection = http.client.HTTPSConnection(host, context=context, timeout=60)
    connection.request("GET", path, headers=headers)
    answer = connection.getresponse()
    equal(answer.status, 200, "the status of a read within the ticket's time")
    read = len(answer.read(1 << 20))

    def is_refused():
        status, _ = target.http("GET", f"https://{host}/files?path=/etc/hostname&username=root", headers)
        check(status in (200, 401, 403), f"a call by the ticket answered {status}")
        return status != 200

    started = time.monotonic()
    check(eventually(is_refused, TICKET_SECS + SKEW_SECS + 5, 1), "the ticket is taken past its time")
    took = time.monotonic() - started
    # What began within it goes on.
    while piece := answer.read(1 << 20):
        read += len(piece)
    equal(read, size, "the bytes of the read that was open at the ticket's end")
    connection.close()
    # The SDK's own ticket has the same end, a day later: a connect gives another.
    same = Sandbox.connect(sbx.sandbox_id, timeout=120)
    text = secrets.token_hex(8)
    same.files.write("/tmp/after", text)
    equal(same.files.read("/tmp/after"), text, "a file through the connected SDK")
    return f"refused after {took:.0f} s"


CASES = [needs("guest")(case) for case in (
    case_a_daemon_that_ends_is_replaced,
    case_a_daemon_that_hangs_is_replaced,
    case_a_daemon_nobody_talks_to_rests,
    case_a_daemon_that_ends_at_rest_is_replaced,
    case_a_ticket_ends_at_its_time,
)]

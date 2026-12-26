"""The data plane, as the SDK reaches it through the cell's ingress: the daemon's commands and files, a guest
port reached as `<port>-<sandbox>.<domain>`, and the guest's egress under the facade's translation of
`allow_internet_access`, `allow_out` and `deny_out`."""

import secrets
import shlex

from e2b import ALL_TRAFFIC, CommandExitException, Sandbox, TimeoutException

import target
from target import Skip, check, equal, eventually, raises

# A guest port no template of the run serves: the port cases start their own server on it.
PORT = 8123

# One HEAD request over bash's /dev/tcp, so a reach needs nothing in the image beyond the bash every SDK
# command runs under; prints the status line.
REACH = (
    r"exec 3<>/dev/tcp/{host}/{port} || exit 7; "
    r"printf 'HEAD / HTTP/1.0\r\nHost: {name}\r\nConnection: close\r\n\r\n' >&3; "
    r'''IFS= read -r -t 15 line <&3; printf '%s\n' "$line"'''
)


# The HTTP server a guest port is served with: python3, else a busybox with its httpd applet.
TOOL = 'command -v python3 || for a in $(busybox --list 2>/dev/null); do [ "$a" = httpd ] && { echo busybox; break; }; done; true'


def run(sbx, cmd, **options):
    return sbx.commands.run(cmd, user=target.USER, **options)


def reached(sbx, family):
    """Whether the guest reached the run's address of the family, and what it read. The node itself answers
    a plain HTTP request that the policy denies, with a 403."""
    host, port = target.reach(family)
    name = f"[{host}]" if ":" in host else host
    try:
        line = run(sbx, REACH.format(host=host, port=port, name=name), timeout=30).stdout.strip()
    except CommandExitException as error:
        return False, f"exit {error.exit_code}: {' '.join(error.stderr.split())[:160]}"
    except TimeoutException:
        return False, "timed out"
    answered = line.startswith("HTTP/") and line.split()[1:2] != ["403"]
    return answered, line[:120] or "no answer"


def need(family):
    if not target.reach(family):
        raise Skip(f"E2B_COMPAT_REACH_{family} is unset: the guests have no such family, or the reach name no such address")
    return target.reach(family)


def families():
    named = [family for family in ("V4", "V6") if target.reach(family)]
    if not named:
        raise Skip("neither E2B_COMPAT_REACH_V4 nor E2B_COMPAT_REACH_V6 is set")
    return named


# ---------------------------------------------------------------- commands


def case_commands_run():
    result = run(target.create(), "echo hello")
    equal((result.exit_code, result.stdout, result.stderr), (0, "hello\n", ""), "the result")


def case_commands_exit_code():
    error = raises(CommandExitException, lambda: run(target.create(), "echo gone >&2; exit 3"))
    equal((error.exit_code, error.stderr), (3, "gone\n"), "the exit code and standard error")


def case_commands_stdout_and_stderr():
    out, err = [], []
    result = run(target.create(), "echo one; echo two >&2; echo three", on_stdout=out.append, on_stderr=err.append)
    equal((result.stdout, result.stderr), ("one\nthree\n", "two\n"), "the result's streams")
    equal(("".join(out), "".join(err)), ("one\nthree\n", "two\n"), "the streams the handlers saw")


def case_commands_environment():
    sbx = target.create(envs={"FROM_CREATE": "created"})
    equal(run(sbx, 'echo "$FROM_CREATE"').stdout, "created\n", "a variable of the create")
    equal(run(sbx, 'echo "$FROM_RUN"', envs={"FROM_RUN": "a b"}).stdout, "a b\n", "a variable of the command")
    over = run(sbx, 'echo "$FROM_CREATE"', envs={"FROM_CREATE": "command"})
    equal(over.stdout, "command\n", "a variable of both")
    equal(run(sbx, 'echo "$FROM_CREATE"').stdout, "created\n", "the next command")


def case_commands_working_directory():
    equal(run(target.create(), "pwd", cwd="/tmp").stdout, "/tmp\n", "the working directory")


def case_commands_in_the_background():
    sbx = target.create()
    handle = sbx.commands.run("sleep 600", background=True, user=target.USER)
    listed = lambda: [p.pid for p in sbx.commands.list()]  # noqa: E731
    check(eventually(lambda: handle.pid in listed(), 10), "the background command is not listed")
    check(sbx.commands.kill(handle.pid), "its kill answered false")
    check(eventually(lambda: handle.pid not in listed(), 10), "still listed after its kill")


# ---------------------------------------------------------------- files


def case_files_write_and_read():
    sbx = target.create()
    path = f"/tmp/conformance-{secrets.token_hex(4)}"
    equal(sbx.files.write(path + ".txt", "line one\nline two\n").path, path + ".txt", "the written path")
    equal(sbx.files.read(path + ".txt"), "line one\nline two\n", "the text read back")
    equal(run(sbx, f"cat {path}.txt").stdout, "line one\nline two\n", "the text a command reads")
    data = bytes(range(256)) * 256
    sbx.files.write(path + ".bin", data)
    equal(bytes(sbx.files.read(path + ".bin", format="bytes")), data, "64 KiB of bytes read back")


def case_files_list_rename_remove():
    sbx = target.create()
    base = f"/tmp/conformance-{secrets.token_hex(4)}"
    check(sbx.files.make_dir(base), "make_dir answered false")
    sbx.files.write(f"{base}/a.txt", "a")
    sbx.files.write(f"{base}/b.txt", "b")
    names = lambda: sorted(entry.name for entry in sbx.files.list(base))  # noqa: E731
    equal(names(), ["a.txt", "b.txt"], "the names listed")
    sbx.files.rename(f"{base}/a.txt", f"{base}/c.txt")
    equal(names(), ["b.txt", "c.txt"], "the names after a rename")
    sbx.files.remove(f"{base}/b.txt")
    equal((sbx.files.exists(f"{base}/b.txt"), sbx.files.exists(f"{base}/c.txt")), (False, True), "what exists")


def case_a_pause_keeps_files_environment_and_processes():
    sbx = target.create(envs={"KEPT": "kept"})
    path, text = f"/tmp/conformance-{secrets.token_hex(4)}", secrets.token_hex(16)
    sbx.files.write(path, text)
    handle = sbx.commands.run("sleep 600", background=True, user=target.USER)
    sbx.pause()
    same = Sandbox.connect(sbx.sandbox_id, timeout=120)
    equal(same.files.read(path), text, "the file after a pause and a resume")
    equal(run(same, 'echo "$KEPT"').stdout, "kept\n", "a create variable after the resume")
    check(handle.pid in [p.pid for p in same.commands.list()], "the background process did not survive the pause")


def case_a_reconnected_sdk_runs_a_command():
    sbx = target.create()
    again = Sandbox.connect(sbx.sandbox_id, timeout=300)
    equal(run(again, "true").exit_code, 0, "a command through a reconnected SDK")


def case_the_daemon_answers_its_health():
    check(target.create().is_running(), "the daemon's health answered the sandbox not running")


# ---------------------------------------------------------------- the daemon's metadata address


def own_id(sbx):
    """The sandbox ID the daemon wrote from the guest's metadata address, polled for 10 s."""
    read = lambda: run(sbx, "cat /run/e2b/.E2B_SANDBOX_ID 2>/dev/null || true").stdout.strip()  # noqa: E731
    found = eventually(lambda: read() == sbx.sandbox_id, 10, 0.2)
    check(found, f"the daemon read no sandbox ID from its metadata address: {read()!r}")


def case_a_sandbox_reads_its_id_from_its_metadata_address():
    own_id(target.create())


def case_a_guest_binds_port_80_beside_its_metadata_address():
    # What answers the address holds no socket on the port: a wildcard bind of the port would fail beside one.
    sbx = target.create()
    own_id(sbx)
    program = (
        "import socket, urllib.request\n"
        "server = socket.socket()\n"
        "server.bind(('0.0.0.0', 80))\n"
        "server.listen(1)\n"
        "opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))\n"
        "token = urllib.request.Request('http://169.254.169.254/latest/api/token', method='PUT')\n"
        "print(opener.open(token, timeout=5).read().decode())\n"
    )
    # The bind raises, and the command exits non-zero, where something holds the port; the token is the
    # metadata address's own, whatever its text.
    answer = sbx.commands.run(f"python3 -c {shlex.quote(program)}", user="root").stdout.strip()
    check(answer, "the metadata address answered no token with port 80 bound in the guest")


def case_a_restored_daemon_accepts_a_credential_of_its_own():
    # A restore hands the daemon a credential its snapshot never held, which it takes only against the hash
    # its metadata address answers.
    if not target.SNAPSHOT_TEMPLATE:
        raise Skip("E2B_COMPAT_SNAPSHOT_TEMPLATE names no template with a startup snapshot")
    sbx = target.create(target.SNAPSHOT_TEMPLATE)
    equal(run(sbx, "echo restored").stdout, "restored\n", "a command in the restored sandbox")
    own_id(sbx)


# ---------------------------------------------------------------- guest ports


def case_a_port_refuses_a_request_without_its_ticket():
    status, _ = target.http("GET", f"https://{target.create().get_host(PORT)}/")
    check(status in (401, 403), f"a port without a ticket answered {status}")


def case_a_port_refuses_the_daemons_ticket():
    sbx = target.create()
    status, _ = target.http("GET", f"https://{sbx.get_host(PORT)}/", {"X-Access-Token": sbx._envd_access_token})
    check(status in (401, 403), f"a port under the daemon's ticket answered {status}")


def case_a_port_is_reached():
    if not target.native_configured():
        raise Skip(
            "a ticket for a guest port other than the daemon's is minted by the native API only: "
            "AGENTRUN_API_URL and AGENTRUN_TENANT_TOKEN_FILE are unset"
        )
    sbx = target.create()
    tool = run(sbx, TOOL).stdout
    if not tool.strip():
        raise Skip("the template's image has no HTTP server to serve a guest port with (python3 or busybox httpd)")
    body = secrets.token_hex(8)
    run(sbx, f"mkdir -p /tmp/www && printf %s {body} > /tmp/www/probe.txt")
    server = f"busybox httpd -f -p {PORT} -h /tmp/www" if "busybox" in tool else f"python3 -m http.server {PORT}"
    handle = sbx.commands.run(server, background=True, cwd="/tmp/www", user=target.USER)
    probe = f"(exec 3<>/dev/tcp/127.0.0.1/{PORT}) 2>/dev/null && echo up || true"
    check(eventually(lambda: run(sbx, probe).stdout == "up\n", 15), f"nothing listens on {PORT} in the guest")
    status, ticket = target.native("POST", f"/v1/sandboxes/{sbx.sandbox_id}/ingress", {"port": PORT, "ttl_secs": 300})
    equal(status, 200, "the native ingress ticket's status")
    status, text = target.http("GET", f"https://{sbx.get_host(PORT)}/probe.txt", {"X-Access-Token": ticket["ticket"]})
    equal((status, text.decode(errors="replace")), (200, body), "the guest port's answer")
    handle.kill()
    return f"served by {tool.strip()}"


# ---------------------------------------------------------------- egress


def case_egress_reaches_ipv4():
    need("V4")
    ok, line = reached(target.create(), "V4")
    check(ok, f"the guest did not reach {target.env('E2B_COMPAT_REACH_V4')}: {line}")
    return line


def case_egress_reaches_ipv6():
    need("V6")
    ok, line = reached(target.create(), "V6")
    check(ok, f"the guest did not reach {target.env('E2B_COMPAT_REACH_V6')}: {line}")
    return line


def case_egress_closed_without_internet_access():
    named = families()
    sbx = target.create(allow_internet_access=False)
    for family in named:
        ok, line = reached(sbx, family)
        check(not ok, f"the {family} address was reached with internet access off: {line}")


def case_egress_allows_only_allow_out():
    host, _ = need("V4")
    sbx = target.create(network={"deny_out": ["0.0.0.0/0"], "allow_out": [host]})
    ok, line = reached(sbx, "V4")
    check(ok, f"the allowed address was not reached: {line}")
    if target.reach("V6"):
        # A deny of all traffic closes both families: only `allow_out` is open.
        ok, line = reached(sbx, "V6")
        check(not ok, f"the IPv6 address outside allow_out was reached: {line}")


def case_egress_denies_a_denied_address():
    host, _ = need("V4")
    sbx = target.create(network={"deny_out": [f"{host}/32"]})
    ok, line = reached(sbx, "V4")
    check(not ok, f"the denied address was reached: {line}")
    if target.reach("V6"):
        ok, line = reached(sbx, "V6")
        check(ok, f"a partial deny closed the IPv6 address too: {line}")


def case_egress_deny_all_by_internet_access_reaches_only_allow_out():
    host, _ = need("V4")
    sbx = target.create(allow_internet_access=False, network={"allow_out": [host]})
    ok, line = reached(sbx, "V4")
    check(ok, f"the allowed address was not reached: {line}")
    if target.reach("V6"):
        ok, line = reached(sbx, "V6")
        check(not ok, f"the IPv6 address outside allow_out was reached: {line}")


def case_egress_allows_only_an_ipv6_allow_out():
    host, _ = need("V6")
    sbx = target.create(network={"deny_out": [ALL_TRAFFIC], "allow_out": [host]})
    ok, line = reached(sbx, "V6")
    check(ok, f"the allowed IPv6 address was not reached: {line}")
    if target.reach("V4"):
        ok, line = reached(sbx, "V4")
        check(not ok, f"the IPv4 address outside allow_out was reached: {line}")


def case_egress_denies_a_denied_ipv6_address():
    host, _ = need("V6")
    ok, line = reached(target.create(), "V6")
    check(ok, f"the IPv6 address is not reached without a deny, so a refusal proves nothing: {line}")
    ok, line = reached(target.create(network={"deny_out": [host]}), "V6")
    check(not ok, f"the denied IPv6 address was reached: {line}")


# Every case runs something in a guest or reaches one.
CASES = [target.needs("guest")(case) for case in (
    case_commands_run,
    case_commands_exit_code,
    case_commands_stdout_and_stderr,
    case_commands_environment,
    case_commands_working_directory,
    case_commands_in_the_background,
    case_files_write_and_read,
    case_files_list_rename_remove,
    case_a_pause_keeps_files_environment_and_processes,
    case_a_reconnected_sdk_runs_a_command,
    case_the_daemon_answers_its_health,
    case_a_sandbox_reads_its_id_from_its_metadata_address,
    case_a_guest_binds_port_80_beside_its_metadata_address,
    case_a_restored_daemon_accepts_a_credential_of_its_own,
    case_a_port_refuses_a_request_without_its_ticket,
    case_a_port_refuses_the_daemons_ticket,
    case_a_port_is_reached,
    case_egress_reaches_ipv4,
    case_egress_reaches_ipv6,
    case_egress_closed_without_internet_access,
    case_egress_allows_only_allow_out,
    case_egress_denies_a_denied_address,
    case_egress_deny_all_by_internet_access_reaches_only_allow_out,
    case_egress_allows_only_an_ipv6_allow_out,
    case_egress_denies_a_denied_ipv6_address,
)]

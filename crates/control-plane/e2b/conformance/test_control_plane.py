"""The control plane through the facade, as the SDK meets it: create, connect, list and query, timeouts,
pause and resume, metrics, kill, and every refusal a client can provoke without harming the cell."""

import os
import secrets

from e2b import (
    ALL_TRAFFIC,
    AuthenticationException,
    Sandbox,
    SandboxException,
    SandboxNotFoundException,
    SandboxQuery,
    SandboxState,
)
from packaging.version import Version

import target
from target import check, equal, eventually, left, near, needs, raises, settles

RUNNING, PAUSED = SandboxState.RUNNING, SandboxState.PAUSED


def key():
    return os.environ["E2B_API_KEY"]


def tag():
    """A label value no other run or case uses: the cell is shared, so a list asks for its own only."""
    return "c" + secrets.token_hex(6)


def listed(query, limit=None):
    paginator = Sandbox.list(query=query, limit=limit)
    pages = []
    while paginator.has_next:
        pages.append(paginator.next_items())
    return pages


def ids(query):
    return sorted(s.sandbox_id for page in listed(query) for s in page)


def lifecycle(info):
    """What the run asked of the lifecycle: a later release adds members of its own to the detail's."""
    return str(info.lifecycle["on_timeout"]), info.lifecycle["auto_resume"]


def gone(sandbox_id):
    try:
        Sandbox.get_info(sandbox_id)
    except SandboxNotFoundException:
        return True
    return False


# ---------------------------------------------------------------- create


def case_create():
    sbx = target.create(timeout=120, metadata={"suite": "create"}, envs={"GREETING": "hello"})
    check(sbx.sandbox_id, "no sandbox ID")
    equal(sbx.sandbox_domain, target.DOMAIN, "the sandbox domain")
    info = sbx.get_info()
    equal(info.sandbox_id, sbx.sandbox_id, "the detail's sandbox ID")
    equal(info.state, RUNNING, "the state")
    equal(info.metadata, target.labels(suite="create"), "the metadata")
    check(info.cpu_count >= 1 and info.memory_mb >= 128, f"the size: {info.cpu_count} vCPU, {info.memory_mb} MiB")
    check(info.template_id, "no template ID")
    check(info.envd_version, "no daemon release")
    check(Version(info.envd_version) >= Version("0.1.0"), f"the daemon release {info.envd_version} is below 0.1.0")
    equal(lifecycle(info), ("kill", False), "the default lifecycle")
    near(left(info.end_at), 120, "seconds to the deadline")
    lived = (info.end_at - info.started_at).total_seconds()
    check(120 <= lived <= 180, f"the deadline is {lived:.0f} s after the start, not 120 to 180")
    return f"{info.cpu_count} vCPU, {info.memory_mb} MiB, envd {info.envd_version}"


def case_create_with_the_default_template():
    sbx = Sandbox.create(metadata=target.labels())
    target.made.append(sbx.sandbox_id)
    equal(sbx.get_info().state, RUNNING, "the state")
    return f"the SDK's default template {Sandbox.default_template!r}"


@needs("snapshot")
def case_create_from_the_snapshot_template():
    run = tag()
    sbx = target.create(target.SNAPSHOT_TEMPLATE, metadata={"suite": run})
    # A restored guest is described as a booted one is: by its detail, a list and the answer of a connect.
    info = sbx.get_info()
    equal(info.state, RUNNING, "the state")
    check(info.envd_version, "the detail names no daemon release")
    settles(lambda: ids(SandboxQuery(metadata={"suite": run})), [sbx.sandbox_id], "the sandboxes listed")
    equal(Sandbox.connect(sbx.sandbox_id, timeout=120).sandbox_id, sbx.sandbox_id, "the connected sandbox")
    if "guest" in target.HAS:
        equal(sbx.commands.run("echo ready", user=target.USER).stdout, "ready\n", "a command's output")


# ---------------------------------------------------------------- deadlines


def case_connect_extends_the_deadline():
    sbx = target.create(timeout=60)
    same = Sandbox.connect(sbx.sandbox_id, timeout=600)
    equal(same.sandbox_id, sbx.sandbox_id, "the connected sandbox")
    near(left(sbx.get_info().end_at), 600, "seconds to the deadline after a longer connect")
    Sandbox.connect(sbx.sandbox_id, timeout=10)
    near(left(sbx.get_info().end_at), 600, "seconds to the deadline after a shorter connect")


def case_set_timeout():
    sbx = target.create(timeout=300)
    sbx.set_timeout(60)
    near(left(sbx.get_info().end_at), 60, "seconds to the deadline after a shorter timeout")
    Sandbox.set_timeout(sbx.sandbox_id, 900)
    near(left(sbx.get_info().end_at), 900, "seconds to the deadline after a longer timeout")


def case_kill_at_the_deadline():
    sbx = target.create(timeout=5)
    target.pass_time(6)
    check(eventually(lambda: gone(sbx.sandbox_id), 90, 2), "still found 90 s after a 5 s deadline")


def case_pause_at_the_deadline():
    sbx = target.create(timeout=10, lifecycle={"on_timeout": "pause", "auto_resume": True})
    target.pass_time(11)
    check(eventually(lambda: sbx.get_info().state == PAUSED, 90, 2), "not paused 90 s after a 10 s deadline")
    equal(lifecycle(sbx.get_info()), ("pause", True), "the lifecycle the detail answers")
    raises(SandboxNotFoundException, lambda: Sandbox.set_timeout(sbx.sandbox_id, 60))
    Sandbox.connect(sbx.sandbox_id, timeout=60)
    equal(sbx.get_info().state, RUNNING, "the state after a connect")


# ---------------------------------------------------------------- egress shapes


def case_egress_deny_all_with_hosts_and_domains_is_served():
    sbx = target.create(network={"deny_out": [ALL_TRAFFIC], "allow_out": ["1.1.1.1", "10.0.0.0/8", "example.com"]})
    equal(sbx.get_info().state, RUNNING, "the state")


def case_egress_denied_ranges_with_allowed_holes_are_served():
    sbx = target.create(network={"deny_out": ["10.0.0.0/8"], "allow_out": ["10.1.0.0/16"]})
    equal(sbx.get_info().state, RUNNING, "the state")


def case_egress_an_allow_list_alone_is_served():
    sbx = target.create(network={"allow_out": ["1.1.1.1"]})
    equal(sbx.get_info().state, RUNNING, "the state")


# ---------------------------------------------------------------- list and query


def case_list_by_metadata():
    run = tag()
    odd = {"suite": run, "label": "a b&c=d/é"}
    one = target.create(metadata=odd)
    two = target.create(metadata={"suite": run, "label": "other"})
    settles(lambda: ids(SandboxQuery(metadata=odd)), [one.sandbox_id], "the sandboxes listed by both labels")
    both = sorted([one.sandbox_id, two.sandbox_id])
    settles(lambda: ids(SandboxQuery(metadata={"suite": run})), both, "the sandboxes listed by one label")
    page = listed(SandboxQuery(metadata={"suite": run, "label": "other"}))
    equal(page[0][0].metadata, target.labels(suite=run, label="other"), "a listed sandbox's metadata")


def case_list_by_state():
    run = tag()
    running = target.create(metadata={"suite": run})
    paused = target.create(metadata={"suite": run})
    paused.pause()

    def by(states):
        query = SandboxQuery(metadata={"suite": run}, state=states)
        return sorted((s.sandbox_id, s.state) for page in listed(query) for s in page)

    settles(lambda: by([PAUSED]), [(paused.sandbox_id, PAUSED)], "the paused sandboxes")
    settles(lambda: by([RUNNING]), [(running.sandbox_id, RUNNING)], "the running sandboxes")
    equal(len(by([RUNNING, PAUSED])), 2, "the sandboxes of both states")


def case_list_by_page():
    run = tag()
    made = sorted(target.create(metadata={"suite": run}).sandbox_id for _ in range(3))
    settles(lambda: ids(SandboxQuery(metadata={"suite": run})), made, "the sandboxes listed")
    pages = listed(SandboxQuery(metadata={"suite": run}), limit=2)
    equal([len(page) for page in pages], [2, 1], "the page sizes")
    equal(sorted(s.sandbox_id for page in pages for s in page), made, "the pages' sandboxes")


# ---------------------------------------------------------------- pause, metrics and kill


def case_pause_and_connect_resumes():
    sbx = target.create()
    sbx.pause()
    equal(sbx.get_info().state, PAUSED, "the state after a pause")
    resumed = Sandbox.connect(sbx.sandbox_id, timeout=120)
    equal(resumed.get_info().state, RUNNING, "the state after a connect of a paused sandbox")


@needs("native-api", "archive")
def case_an_archived_sandbox_is_paused():
    run = tag()
    sbx = target.create(metadata={"suite": run})
    if "guest" in target.HAS:
        sbx.files.write("/tmp/archived", run)
    status, answer = target.native("POST", f"/v1/sandboxes/{sbx.sandbox_id}:pause", {"retention": "archived"})
    check(status in (200, 202), f"the archived pause answered {status}: {answer}")
    query = SandboxQuery(metadata={"suite": run}, state=[PAUSED])
    settles(lambda: ids(query), [sbx.sandbox_id], "the paused sandboxes listed, the archived one once", 90)
    equal(sbx.get_info().state, PAUSED, "the state")
    same = Sandbox.connect(sbx.sandbox_id, timeout=120)
    equal(same.get_info().state, RUNNING, "the state after a connect")
    if "guest" in target.HAS:
        equal(same.files.read("/tmp/archived"), run, "the file after the archive")


def case_a_second_pause():
    sbx = target.create()
    sbx.pause()
    Sandbox.pause(sbx.sandbox_id)
    equal(sbx.get_info().state, PAUSED, "the state after two pauses")


def case_a_paused_sandbox_takes_no_timeout():
    sbx = target.create()
    sbx.pause()
    raises(SandboxNotFoundException, lambda: sbx.set_timeout(60))


def case_metrics():
    sbx = target.create()

    def sample():
        try:
            return sbx.get_metrics()
        except SandboxException as error:
            # The daemon's first figures follow its start: a 503 until then.
            if str(error).startswith("503:"):
                return None
            raise

    metrics = eventually(sample, 30, 2)
    check(metrics, "no figures within 30 s of the create")
    equal(len(metrics), 1, "samples")
    one = metrics[0]
    check(one.cpu_count >= 1 and one.mem_total > 0, f"the figures: {one}")
    check(0 <= one.mem_used <= one.mem_total, f"memory used {one.mem_used} of {one.mem_total}")
    check(one.timestamp.tzinfo is not None, "the sample's time has no zone")
    near(target.left(one.timestamp), 0, "the sample's age")
    sbx.pause()
    error = raises(SandboxException, sbx.get_metrics)
    return f"cpu {one.cpu_used_pct}% of {one.cpu_count}, mem {one.mem_used}/{one.mem_total}; paused: {error}"


def case_kill_twice():
    sbx = target.create()
    equal(Sandbox.kill(sbx.sandbox_id), True, "the first kill")
    equal(Sandbox.kill(sbx.sandbox_id), False, "the second kill")
    raises(SandboxNotFoundException, lambda: Sandbox.get_info(sbx.sandbox_id))
    raises(SandboxNotFoundException, lambda: Sandbox.connect(sbx.sandbox_id))


def case_an_unknown_sandbox():
    unknown = "i" + secrets.token_hex(12)
    raises(SandboxNotFoundException, lambda: Sandbox.get_info(unknown))
    equal(Sandbox.kill(unknown), False, "a kill of an unknown sandbox")
    raises(SandboxNotFoundException, lambda: Sandbox.connect(unknown))
    raises(SandboxNotFoundException, lambda: Sandbox.set_timeout(unknown, 60))
    raises(SandboxNotFoundException, lambda: Sandbox.pause(unknown))


# ---------------------------------------------------------------- refusals


def case_refusal_without_a_key():
    equal(target.facade("GET", "/v2/sandboxes")[0], 401, "a list without a key")
    equal(target.facade("GET", "/templates")[0], 401, "an unserved route without a key")


def case_refusal_a_malformed_key():
    # The SDK's own example key: its form passes the SDK's check, not the facade's.
    malformed = "e2b_" + "0" * 40
    raises(AuthenticationException, lambda: target.create(api_key=malformed))
    raises(AuthenticationException, lambda: Sandbox.list(api_key=malformed).next_items())


def case_refusal_an_unknown_key():
    unknown = "e2b_" + secrets.token_hex(32)
    raises(AuthenticationException, lambda: target.create(api_key=unknown))
    raises(AuthenticationException, lambda: Sandbox.list(api_key=unknown).next_items())


def case_refusal_an_unknown_template():
    raises(SandboxException, lambda: target.create("absent-" + secrets.token_hex(4)), "404:")


def case_refusal_a_template_without_the_daemon():
    error = raises(SandboxException, lambda: target.create(target.PLAIN_TEMPLATE), "400:")
    check("envd" in str(error), f"the refusal does not name envd: {error}")


def case_refusal_an_unserved_field():
    error = raises(SandboxException, lambda: target.create(network={"mask_request_host": "x.example"}), "400:")
    check("mask" in str(error), f"the refusal does not name the field: {error}")
    # What an SDK sends for `network.rules` and `mcp`: the first would open less than was asked, the second nothing.
    for name, body in (
        ("rules", {"network": {"rules": {"api.example.com": [{"transform": {"headers": {"X-A": "b"}}}]}}}),
        ("mcp", {"mcp": {"browserbase": {"apiKey": "x"}}}),
    ):
        status, text = target.facade("POST", "/sandboxes", key(), {"templateID": target.TEMPLATE, **body})
        check(status == 400 and name in text.decode(), f"a create with {name} answered {status}: {text[:200]!r}")


def case_refusal_a_domain_without_a_deny_all():
    error = raises(SandboxException, lambda: target.create(network={"allow_out": ["example.com"]}), "400:")
    check("ALL_TRAFFIC" in str(error), f"the refusal does not name ALL_TRAFFIC: {error}")


def case_refusal_an_entry_that_is_no_address_cidr_or_domain():
    error = raises(SandboxException, lambda: target.create(network={"deny_out": ["not an address"]}), "400:")
    check("not an address" in str(error), f"the refusal does not name the entry: {error}")


def case_refusal_a_timeout_out_of_range():
    raises(SandboxException, lambda: target.create(timeout=604_801), "400:")


def case_refusal_a_reserved_environment_name():
    raises(SandboxException, lambda: target.create(envs={"AGENTRUN_INTERNAL_PROBE": "1"}), "400:")


def case_refusal_a_body_above_the_limit():
    body = b'{"templateID": "' + b"x" * 70_000 + b'"}'
    equal(target.facade("POST", "/sandboxes", key(), body)[0], 413, "a create of 70 kB")


def case_refusal_unserved_routes():
    sbx = target.create()
    raises(SandboxException, sbx.create_snapshot, "501:")
    raises(SandboxException, lambda: sbx.update_network({"deny_out": ["10.0.0.0/8"]}), "501:")
    for method, path in (
        ("GET", "/templates"),
        ("GET", "/snapshots"),
        ("POST", f"/sandboxes/{sbx.sandbox_id}/resume"),
        ("GET", f"/sandboxes/{sbx.sandbox_id}/logs"),
    ):
        equal(target.facade(method, path, key())[0], 501, f"{method} {path}")


CASES = [
    case_create,
    case_create_with_the_default_template,
    case_create_from_the_snapshot_template,
    case_connect_extends_the_deadline,
    case_set_timeout,
    case_kill_at_the_deadline,
    case_pause_at_the_deadline,
    case_egress_deny_all_with_hosts_and_domains_is_served,
    case_egress_denied_ranges_with_allowed_holes_are_served,
    case_egress_an_allow_list_alone_is_served,
    case_list_by_metadata,
    case_list_by_state,
    case_list_by_page,
    case_pause_and_connect_resumes,
    case_an_archived_sandbox_is_paused,
    case_a_second_pause,
    case_a_paused_sandbox_takes_no_timeout,
    case_metrics,
    case_kill_twice,
    case_an_unknown_sandbox,
    case_refusal_without_a_key,
    case_refusal_a_malformed_key,
    case_refusal_an_unknown_key,
    case_refusal_an_unknown_template,
    case_refusal_a_template_without_the_daemon,
    case_refusal_an_unserved_field,
    case_refusal_a_domain_without_a_deny_all,
    case_refusal_an_entry_that_is_no_address_cidr_or_domain,
    case_refusal_a_timeout_out_of_range,
    case_refusal_a_reserved_environment_name,
    case_refusal_a_body_above_the_limit,
    case_refusal_unserved_routes,
]

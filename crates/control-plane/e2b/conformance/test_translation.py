"""What the facade makes of a request: the native create behind it, the exact figures of its answers, the instant a
deadline passes, and what it refuses before anything native happens. The SDK sees little of it, so these cases need a
target whose native side the run can read, whose clock it can move, or whose tenants and limits it can choose."""

import json
import secrets

import e2b
from e2b import ALL_TRAFFIC, RateLimitException, Sandbox, SandboxException, SandboxNotFoundException, SandboxState

import target
from target import Failed, check, equal, needs, raises

RUNNING, PAUSED = SandboxState.RUNNING, SandboxState.PAUSED
# What the SDK raises for a 503: later releases have a class for it, which is no SandboxException.
BUSY = getattr(e2b, "ServiceBusyException", SandboxException)


def creates():
    return target.sim("GET", "/_sim/creates")


def last_create():
    made = creates()
    check(made, "the facade made no native create")
    return made[-1]


def seconds(end_at):
    return round(target.left(end_at))


def source_of(create):
    """`boot` or `restore`, and the template, of a native create."""
    source = create["source"]
    return "restore" if "from" in source else "boot", source["template"]


def refused(prefix, *args, **options):
    """A create that must raise a plain SandboxException starting with `prefix` and make no native create."""
    count = len(creates())
    error = raises(SandboxException, lambda: target.create(*args, **options), prefix, exactly=True)
    equal(len(creates()), count, "native creates after a refused create")
    return str(error)


def policy():
    """The inline document of the last native create's network policy, whatever its nesting."""
    network = last_create().get("network")
    check(network is not None, "the create carries no network")
    stack = [network["policy"]]
    while stack:
        item = stack.pop()
        if isinstance(item, dict):
            if "allow" in item:
                return item
            stack.extend(item.values())
        elif isinstance(item, list):
            stack.extend(item)
    raise Failed(f"no inline policy: {json.dumps(network)}")


def values(rules, name):
    return sorted(value for rule in rules for value in (rule.get(name) or []))


# ---------------------------------------------------------------- creates


@needs("native", "clock")
def case_a_create():
    sbx = target.create(timeout=120, metadata={"suite": "create"}, envs={"GREETING": "hello"})
    info = sbx.get_info()
    equal((info.cpu_count, info.memory_mb), (2, 2048), "the size")
    equal(info.template_id, "tenant01/base:2", "the template and its version")
    equal(seconds(info.end_at), 120, "seconds to the deadline")
    create = last_create()
    equal(source_of(create), ("boot", "tenant01/base@2"), "the native source")
    equal(create["labels"], target.labels(suite="create"), "the native labels")
    equal(create["lifecycle"]["ttl_secs"], 120, "the native TTL")
    equal(create["lifecycle"]["on_expiry"], "kill", "the native expiry action")
    check("GREETING" in json.dumps(create.get("env")), f"the environment did not reach the create: {create.get('env')}")


@needs("native")
def case_a_create_with_no_template_boots_the_default():
    target.made.append(Sandbox.create().sandbox_id)
    equal(source_of(last_create()), ("boot", "tenant01/base@2"), "the native source")


@needs("native", "snapshot")
def case_a_create_restores_a_ready_startup_snapshot():
    target.create(target.SNAPSHOT_TEMPLATE)
    equal(source_of(last_create()), ("restore", "tenant01/snap@2"), "the native source")


# ---------------------------------------------------------------- deadlines, pauses and figures


@needs("native", "clock")
def case_a_deadline_passes_at_its_second():
    sbx = target.create(timeout=60, lifecycle={"on_timeout": "pause", "auto_resume": True})
    lifecycle = last_create()["lifecycle"]
    equal((lifecycle["on_expiry"], lifecycle["auto_resume"]), ("pause", True), "the native expiry")
    target.pass_time(59)
    equal(sbx.get_info().state, RUNNING, "the state before the deadline")
    target.pass_time(2)
    equal(sbx.get_info().state, PAUSED, "the state after the deadline")


@needs("clock")
def case_a_timeout_is_exact():
    sbx = target.create(timeout=300)
    sbx.set_timeout(30)
    equal(seconds(sbx.get_info().end_at), 30, "seconds to the deadline after a shorter timeout")
    Sandbox.connect(sbx.sandbox_id, timeout=600)
    equal(seconds(sbx.get_info().end_at), 600, "seconds to the deadline after a longer connect")
    Sandbox.connect(sbx.sandbox_id, timeout=10)
    equal(seconds(sbx.get_info().end_at), 600, "a shorter connect does not shorten the deadline")


@needs("native")
def case_a_pause_keeps_the_memory():
    sbx = target.create()
    sbx.pause()
    equal(target.sim("GET", f"/_sim/sandboxes/{sbx.sandbox_id}")["pause_kind"], "memory", "the native pause kind")


@needs("native", "clock")
def case_metrics_carry_the_nodes_figures():
    sbx = target.create()
    (one,) = sbx.get_metrics()
    equal(
        (one.cpu_count, one.mem_total, one.mem_used, one.mem_cache, one.disk_used, one.disk_total, one.cpu_used_pct),
        (2, 2_147_483_648, 536_870_912, 1_048_576, 0, 4_294_967_296, 12.5),
        "the sample's figures",
    )
    equal(one.timestamp.microsecond, 0, "the sample's time is in whole seconds")
    equal(seconds(one.timestamp), 0, "the sample's time is the call's")
    sbx.pause()
    raises(SandboxException, sbx.get_metrics, "409:", exactly=True)


# ---------------------------------------------------------------- egress


@needs("native")
def case_egress_no_internet_access():
    target.create(allow_internet_access=False)
    equal(policy()["allow"]["mode"], "none", "the allow mode")


@needs("native")
def case_egress_deny_all_allows_only_allow_out():
    target.create(network={"deny_out": [ALL_TRAFFIC], "allow_out": ["1.1.1.1", "10.0.0.0/16", "10.1.0.0/16", "example.com"]})
    allow = policy()["allow"]
    equal(allow["mode"], "rules", "the allow mode")
    equal(values(allow["rules"], "cidrs"), ["1.1.1.1/32", "10.0.0.0/15"], "the allowed CIDRs, aggregated")
    equal(values(allow["rules"], "domains"), ["example.com"], "the allowed domains")


@needs("native")
def case_egress_partial_deny():
    target.create(network={"deny_out": ["10.0.0.0/8"], "allow_out": ["10.0.0.0/9"]})
    document = policy()
    equal(document["allow"]["mode"], "unrestricted", "the allow mode")
    equal(values(document["deny"], "cidrs"), ["10.128.0.0/9"], "the denied CIDRs less the allowed ones")


# ---------------------------------------------------------------- refusals


@needs("native")
def case_a_refused_create_makes_no_native_one():
    check("deny out" in refused("400:", network={"allow_out": ["example.com"]}), "the refusal is not the SDK's for a block-all")
    refused("400:", network={"deny_out": [ALL_TRAFFIC, "example.com"]})
    refused("404:", "absent-" + secrets.token_hex(4))
    refused("400:", target.PLAIN_TEMPLATE)
    refused("400:", network={"mask_request_host": "x.example"})


@needs("tenants")
def case_a_revoked_tenant():
    revoked = target.env("AGENTRUN_E2B_REVOKED_KEY")
    raises(SandboxException, lambda: target.create(api_key=revoked), "403:", exactly=True)


@needs("tenants")
def case_another_tenants_sandbox_is_not_found():
    sbx = target.create()
    other = target.env("AGENTRUN_E2B_OTHER_KEY")
    raises(SandboxNotFoundException, lambda: Sandbox.get_info(sbx.sandbox_id, api_key=other))
    equal(Sandbox.kill(sbx.sandbox_id, api_key=other), False, "a kill by another tenant")
    equal(sbx.get_info().state, RUNNING, "the state after it")


@needs("refusals")
def case_a_refused_pause_raises():
    sbx = target.create()
    reason = "the hook before a checkpoint said no"
    target.sim("POST", "/_sim/refuse-pause", {"code": "lifecycle_conflict", "message": reason})
    # One pause alone is refused: an SDK that sent it again would raise nothing.
    error = str(raises(BUSY, sbx.pause, "503:", exactly=True))
    check(reason in error, f"the refusal does not say why: {error}")
    equal(sbx.get_info().state, RUNNING, "the state after a refused pause")
    sbx.pause()
    equal(sbx.get_info().state, PAUSED, "the state after the next pause")


@needs("rate")
def case_a_spent_rate_budget():
    target.sim("POST", "/_sim/rate", {"limited": True})
    try:
        raises(RateLimitException, lambda: Sandbox.list().next_items())
        raises(RateLimitException, lambda: target.create())
    finally:
        target.sim("POST", "/_sim/rate", {"limited": False})


CASES = [
    case_a_create,
    case_a_create_with_no_template_boots_the_default,
    case_a_create_restores_a_ready_startup_snapshot,
    case_a_deadline_passes_at_its_second,
    case_a_timeout_is_exact,
    case_a_pause_keeps_the_memory,
    case_metrics_carry_the_nodes_figures,
    case_egress_no_internet_access,
    case_egress_deny_all_allows_only_allow_out,
    case_egress_partial_deny,
    case_a_refused_create_makes_no_native_one,
    case_a_revoked_tenant,
    case_another_tenants_sandbox_is_not_found,
    case_a_refused_pause_raises,
    case_a_spent_rate_budget,
]

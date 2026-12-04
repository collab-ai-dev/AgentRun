#!/usr/bin/env python3
"""The E2B SDK qualification suite, simulated target: the official Python SDK against the facade.

The facade runs over an in-process simulated backend with the templates `base`, `snap` (a startup
checkpoint is ready, so a create restores) and `plain` (no SDK daemon). The server also answers a few
simulator routes under /_sim: the clock (advancing it acts on every passed deadline), the native creates
the facade made, the rate verdict, and a sandbox's native record.

Environment:
    E2B_API_URL, E2B_API_KEY, E2B_DOMAIN   the facade, a key of the tenant that owns the templates,
                                           the SDK domain
    AGENTRUN_E2B_SIM_URL                   the simulator routes
    AGENTRUN_E2B_OTHER_KEY                 a key of another tenant
    AGENTRUN_E2B_REVOKED_KEY               a key of a revoked tenant
    AGENTRUN_E2B_UNKNOWN_KEY               a well-formed key no tenant holds
    AGENTRUN_E2B_SDK_CANDIDATE=1           run against an SDK release other than the qualified one

One line a case, then `e2b conformance: P of T cases passed`; the exit status is non-zero unless every
case passed and at least one ran.
"""

import datetime
import importlib.metadata
import json
import os
import sys
import traceback
import urllib.request

QUALIFIED = "2.26.0"
DAY = 86_400


def refuse(message):
    print(f"refused: {message}", flush=True)
    sys.exit(2)


if os.environ.get("E2B_SANDBOX_URL"):
    refuse("E2B_SANDBOX_URL is set: the SDK would send every daemon call there, past the facade")
try:
    INSTALLED = importlib.metadata.version("e2b")
except importlib.metadata.PackageNotFoundError:
    refuse("the e2b package is not installed")
if INSTALLED != QUALIFIED and os.environ.get("AGENTRUN_E2B_SDK_CANDIDATE") != "1":
    refuse(f"e2b=={INSTALLED} is not the qualified release {QUALIFIED} (set AGENTRUN_E2B_SDK_CANDIDATE=1 to qualify it)")

from e2b import (  # noqa: E402  (the refusals above run before the SDK loads)
    AuthenticationException,
    RateLimitException,
    Sandbox,
    SandboxException,
    SandboxNotFoundException,
    SandboxQuery,
    SandboxState,
)

SIM = os.environ["AGENTRUN_E2B_SIM_URL"].rstrip("/")
DOMAIN = os.environ["E2B_DOMAIN"]


# ---------------------------------------------------------------- the simulator


def sim(method, path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(SIM + path, data=data, method=method)
    if data is not None:
        request.add_header("content-type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            text = response.read()
            return response.status, (json.loads(text) if text else None)
    except urllib.error.HTTPError as error:
        text = error.read()
        return error.code, (json.loads(text) if text else None)


def now():
    return datetime.datetime.fromtimestamp(sim("GET", "/_sim/now")[1]["now_ms"] / 1000, tz=datetime.timezone.utc)


def advance(seconds):
    sim("POST", "/_sim/advance", {"ms": int(seconds * 1000)})


def creates():
    return sim("GET", "/_sim/creates")[1]


def native(sandbox_id):
    status, body = sim("GET", f"/_sim/sandboxes/{sandbox_id}")
    return body if status == 200 else None


def last_create():
    made = creates()
    check(made, "the facade made no native create")
    return made[-1]


# ---------------------------------------------------------------- checks


class Failed(Exception):
    pass


def check(condition, message):
    if not condition:
        raise Failed(message)


def equal(actual, expected, what):
    if actual != expected:
        raise Failed(f"{what}: {actual!r}, expected {expected!r}")


def raises(exception, call, prefix=None):
    """Runs `call`, which must raise `exception` (exactly that class, not a subclass of it), whose text
    starts with `prefix` where one is given; answers the exception."""
    try:
        call()
    except Exception as error:  # noqa: BLE001
        if type(error) is not exception:
            raise Failed(f"raised {type(error).__name__}({error}), expected {exception.__name__}") from error
        if prefix is not None and not str(error).startswith(prefix):
            raise Failed(f"{exception.__name__}({error}) does not start with {prefix!r}") from error
        return error
    raise Failed(f"no {exception.__name__} was raised")


def seconds(delta):
    return round(delta.total_seconds())


def source_of(create):
    """`boot` or `restore`, and the template, of a native create."""
    source = create["source"]
    kind = "restore" if "from" in source else "boot"
    return kind, source["template"]


def no_new_create(call):
    """Runs `call`, a refused create, and checks it made no native create; answers what it answers."""
    count = len(creates())
    error = call()
    equal(len(creates()), count, "native creates after a refused create")
    return error


# ---------------------------------------------------------------- control-plane cases


def case_create():
    sbx = Sandbox.create("base", timeout=120, metadata={"suite": "create"}, envs={"GREETING": "hello"})
    check(sbx.sandbox_id, "no sandbox ID")
    equal(sbx.sandbox_domain, DOMAIN, "the sandbox domain")
    info = sbx.get_info()
    equal(info.sandbox_id, sbx.sandbox_id, "the detail's sandbox ID")
    equal(info.state, SandboxState.RUNNING, "the state")
    equal(info.metadata, {"suite": "create"}, "the metadata")
    equal((info.cpu_count, info.memory_mb), (2, 2048), "the size")
    check(info.template_id.startswith("art1-"), f"the template ID is not an artifact ID: {info.template_id}")
    equal(seconds(info.end_at - now()), 120, "seconds to the deadline")
    create = last_create()
    equal(source_of(create), ("boot", "tenant01/base@2"), "the native source")
    equal(create["labels"], {"suite": "create"}, "the native labels")
    equal(create["lifecycle"]["ttl_secs"], 120, "the native TTL")
    equal(create["lifecycle"]["on_expiry"], "kill", "the native expiry action")
    check("GREETING" in json.dumps(create.get("env")), f"the environment did not reach the create: {create.get('env')}")
    sbx.kill()


def case_create_with_no_template():
    sbx = Sandbox.create()
    equal(source_of(last_create()), ("boot", "tenant01/base@2"), "the default template's native source")
    equal(sbx.get_info().state, SandboxState.RUNNING, "the state")
    sbx.kill()


def case_create_from_a_snapshot():
    sbx = Sandbox.create("snap")
    equal(source_of(last_create()), ("restore", "tenant01/snap@2"), "the native source")
    equal(sbx.get_info().state, SandboxState.RUNNING, "the state")
    sbx.kill()


def case_set_timeout():
    sbx = Sandbox.create("base", timeout=300)
    sbx.set_timeout(30)
    equal(seconds(sbx.get_info().end_at - now()), 30, "seconds to the deadline after a shorter timeout")
    Sandbox.set_timeout(sbx.sandbox_id, 900)
    equal(seconds(sbx.get_info().end_at - now()), 900, "seconds to the deadline after a longer timeout")
    sbx.kill()


def case_connect_extends_and_resumes():
    sbx = Sandbox.create("base", timeout=60)
    same = Sandbox.connect(sbx.sandbox_id, timeout=600)
    equal(same.sandbox_id, sbx.sandbox_id, "the connected sandbox")
    equal(seconds(sbx.get_info().end_at - now()), 600, "seconds to the deadline after a longer connect")
    Sandbox.connect(sbx.sandbox_id, timeout=10)
    equal(seconds(sbx.get_info().end_at - now()), 600, "a shorter connect does not shorten the deadline")
    sbx.pause()
    equal(sbx.get_info().state, SandboxState.PAUSED, "the state after a pause")
    resumed = Sandbox.connect(sbx.sandbox_id, timeout=120)
    equal(resumed.get_info().state, SandboxState.RUNNING, "the state after a connect of a paused sandbox")
    sbx.kill()


def case_a_second_pause():
    sbx = Sandbox.create("base")
    sbx.pause()
    Sandbox.pause(sbx.sandbox_id)
    equal(sbx.get_info().state, SandboxState.PAUSED, "the state after two pauses")
    equal(native(sbx.sandbox_id)["pause_kind"], "memory", "the native pause kind")
    sbx.kill()


def case_kill_twice():
    sbx = Sandbox.create("base")
    equal(Sandbox.kill(sbx.sandbox_id), True, "the first kill")
    equal(Sandbox.kill(sbx.sandbox_id), False, "the second kill")
    raises(SandboxNotFoundException, lambda: Sandbox.get_info(sbx.sandbox_id))
    raises(SandboxNotFoundException, lambda: Sandbox.connect(sbx.sandbox_id))


def case_pause_at_timeout():
    sbx = Sandbox.create("base", timeout=60, lifecycle={"on_timeout": "pause", "auto_resume": True})
    create = last_create()
    equal(create["lifecycle"]["on_expiry"], "pause", "the native expiry action")
    equal(create["lifecycle"]["auto_resume"], True, "the native auto resume")
    advance(59)
    equal(sbx.get_info().state, SandboxState.RUNNING, "the state before the deadline")
    advance(2)
    info = sbx.get_info()
    equal(info.state, SandboxState.PAUSED, "the state after the deadline")
    equal(info.lifecycle, {"on_timeout": "pause", "auto_resume": True}, "the lifecycle the detail answers")
    raises(SandboxNotFoundException, lambda: Sandbox.set_timeout(sbx.sandbox_id, 60))
    Sandbox.connect(sbx.sandbox_id, timeout=60)
    equal(sbx.get_info().state, SandboxState.RUNNING, "the state after a connect")
    sbx.kill()


def case_metrics():
    sbx = Sandbox.create("base")
    metrics = sbx.get_metrics()
    equal(len(metrics), 1, "samples")
    sample = metrics[0]
    equal(
        (sample.cpu_count, sample.mem_total, sample.mem_used, sample.mem_cache, sample.disk_used, sample.disk_total),
        (2, 2_147_483_648, 536_870_912, 1_048_576, 0, 4_294_967_296),
        "the sample's figures",
    )
    equal(sample.cpu_used_pct, 12.5, "the CPU use")
    check(sample.timestamp.tzinfo is not None, "the sample's time has no zone")
    equal(sample.timestamp.microsecond, 0, "the sample's time is in whole seconds")
    equal(seconds(sample.timestamp - now()), 0, "the sample's time is the call's")
    sbx.pause()
    raises(SandboxException, sbx.get_metrics, "409:")
    sbx.kill()


def listed(query, limit=None):
    paginator = Sandbox.list(query=query, limit=limit)
    pages = []
    while paginator.has_next:
        pages.append(paginator.next_items())
    return pages


def case_list_by_metadata():
    odd = {"suite": "list-metadata", "label": "a b&c=d/é"}
    one = Sandbox.create("base", metadata=odd)
    two = Sandbox.create("base", metadata={"suite": "list-metadata", "label": "other"})
    pages = listed(SandboxQuery(metadata=odd))
    ids = [s.sandbox_id for page in pages for s in page]
    equal(ids, [one.sandbox_id], "the sandboxes listed by both labels")
    pages = listed(SandboxQuery(metadata={"suite": "list-metadata"}))
    equal(sorted(s.sandbox_id for page in pages for s in page), sorted([one.sandbox_id, two.sandbox_id]), "by one label")
    equal(pages[0][0].metadata["suite"], "list-metadata", "a listed sandbox's metadata")
    one.kill()
    two.kill()


def case_list_by_state():
    running = Sandbox.create("base", metadata={"suite": "list-state"})
    paused = Sandbox.create("base", metadata={"suite": "list-state"})
    paused.pause()
    by = lambda states: [  # noqa: E731
        (s.sandbox_id, s.state)
        for page in listed(SandboxQuery(metadata={"suite": "list-state"}, state=states))
        for s in page
    ]
    equal(by([SandboxState.PAUSED]), [(paused.sandbox_id, SandboxState.PAUSED)], "the paused sandboxes")
    equal(by([SandboxState.RUNNING]), [(running.sandbox_id, SandboxState.RUNNING)], "the running sandboxes")
    equal(len(by([SandboxState.RUNNING, SandboxState.PAUSED])), 2, "both states")
    running.kill()
    paused.kill()


def case_list_by_page():
    made = [Sandbox.create("base", metadata={"suite": "list-page"}) for _ in range(3)]
    pages = listed(SandboxQuery(metadata={"suite": "list-page"}), limit=2)
    equal([len(page) for page in pages], [2, 1], "the page sizes")
    equal(sorted(s.sandbox_id for page in pages for s in page), sorted(s.sandbox_id for s in made), "the pages' sandboxes")
    for sbx in made:
        sbx.kill()


# ---------------------------------------------------------------- egress cases


def policy_of(create):
    network = create.get("network")
    check(network is not None, "the create carries no network")
    return network["policy"]


def inline(policy):
    """The inline document of a native policy selection, whatever its nesting."""
    text = json.dumps(policy)
    check('"allow"' in text, f"no inline policy: {text}")
    stack = [policy]
    while stack:
        item = stack.pop()
        if isinstance(item, dict):
            if "allow" in item:
                return item
            stack.extend(item.values())
        elif isinstance(item, list):
            stack.extend(item)
    raise Failed(f"no inline policy: {text}")


def case_egress_no_internet_access():
    sbx = Sandbox.create("base", allow_internet_access=False)
    document = inline(policy_of(last_create()))
    equal(document["allow"]["mode"], "none", "the allow mode")
    sbx.kill()


def case_egress_deny_all_allows_only_allow_out():
    sbx = Sandbox.create(
        "base",
        network={"deny_out": ["0.0.0.0/0"], "allow_out": ["1.1.1.1", "10.0.0.0/16", "10.1.0.0/16", "example.com"]},
    )
    document = inline(policy_of(last_create()))
    equal(document["allow"]["mode"], "rules", "the allow mode")
    rules = document["allow"]["rules"]
    cidrs = sorted(c for r in rules for c in (r.get("cidrs") or []))
    domains = sorted(d for r in rules for d in (r.get("domains") or []))
    equal(cidrs, ["1.1.1.1/32", "10.0.0.0/15"], "the allowed CIDRs, aggregated")
    equal(domains, ["example.com"], "the allowed domains")
    sbx.kill()


def case_egress_partial_deny():
    sbx = Sandbox.create("base", network={"deny_out": ["10.0.0.0/8"], "allow_out": ["10.0.0.0/9"]})
    document = inline(policy_of(last_create()))
    equal(document["allow"]["mode"], "unrestricted", "the allow mode")
    denied = sorted(c for r in document["deny"] for c in (r.get("cidrs") or []))
    equal(denied, ["10.128.0.0/9"], "the denied CIDRs less the allowed ones")
    sbx.kill()


def case_egress_a_domain_needs_a_deny_all():
    error = no_new_create(
        lambda: raises(SandboxException, lambda: Sandbox.create("base", network={"allow_out": ["example.com"]}), "400:"),
    )
    check("deny out" in str(error), f"the refusal is not the SDK's message for a block-all: {error}")
    no_new_create(
        lambda: raises(SandboxException, lambda: Sandbox.create("base", network={"deny_out": ["0.0.0.0/0", "example.com"]}), "400:"),
    )


# ---------------------------------------------------------------- refusals


def case_refusal_an_unknown_key():
    key = os.environ["AGENTRUN_E2B_UNKNOWN_KEY"]
    raises(AuthenticationException, lambda: Sandbox.create("base", api_key=key))
    raises(AuthenticationException, lambda: Sandbox.list(api_key=key).next_items())


def case_refusal_a_revoked_tenant():
    raises(SandboxException, lambda: Sandbox.create("base", api_key=os.environ["AGENTRUN_E2B_REVOKED_KEY"]), "403:")


def case_refusal_an_unknown_template():
    no_new_create(lambda: raises(SandboxException, lambda: Sandbox.create("nothing-here"), "404:"))
    # Another tenant's sandbox is not found either.
    sbx = Sandbox.create("base")
    raises(SandboxNotFoundException, lambda: Sandbox.get_info(sbx.sandbox_id, api_key=os.environ["AGENTRUN_E2B_OTHER_KEY"]))
    sbx.kill()


def case_refusal_a_template_without_the_daemon():
    error = no_new_create(lambda: raises(SandboxException, lambda: Sandbox.create("plain"), "400:"))
    check("envd" in str(error), f"the refusal does not name envd: {error}")


def case_refusal_an_unserved_field():
    error = no_new_create(
        lambda: raises(SandboxException, lambda: Sandbox.create("base", network={"mask_request_host": "x.example"}), "400:"),
    )
    check("maskRequestHost" in str(error) or "mask" in str(error), f"the refusal does not name the field: {error}")


def case_refusal_an_unserved_route():
    sbx = Sandbox.create("base")
    raises(SandboxException, sbx.create_snapshot, "501:")
    sbx.kill()


def case_refusal_a_spent_rate_budget():
    sim("POST", "/_sim/rate", {"limited": True})
    try:
        raises(RateLimitException, lambda: Sandbox.list().next_items())
        raises(RateLimitException, lambda: Sandbox.create("base"))
    finally:
        sim("POST", "/_sim/rate", {"limited": False})


CASES = [
    case_create,
    case_create_with_no_template,
    case_create_from_a_snapshot,
    case_set_timeout,
    case_connect_extends_and_resumes,
    case_a_second_pause,
    case_kill_twice,
    case_pause_at_timeout,
    case_metrics,
    case_list_by_metadata,
    case_list_by_state,
    case_list_by_page,
    case_egress_no_internet_access,
    case_egress_deny_all_allows_only_allow_out,
    case_egress_partial_deny,
    case_egress_a_domain_needs_a_deny_all,
    case_refusal_an_unknown_key,
    case_refusal_a_revoked_tenant,
    case_refusal_an_unknown_template,
    case_refusal_a_template_without_the_daemon,
    case_refusal_an_unserved_field,
    case_refusal_an_unserved_route,
    case_refusal_a_spent_rate_budget,
]


def main():
    passed = 0
    for case in CASES:
        name = case.__name__[len("case_") :]
        try:
            case()
        except Exception as error:  # noqa: BLE001
            print(f"FAIL {name}: {type(error).__name__}: {error}", flush=True)
            if not isinstance(error, Failed):
                traceback.print_exc()
            continue
        passed += 1
        print(f"ok   {name}", flush=True)
    print(f"e2b conformance: {passed} of {len(CASES)} cases passed (e2b=={INSTALLED}, simulated target)", flush=True)
    return 0 if CASES and passed == len(CASES) else 1


if __name__ == "__main__":
    sys.exit(main())

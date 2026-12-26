"""What a conformance run targets, as its environment addresses it, and the checks every suite uses: a cell, or
the facade over the simulated backend, which answers in seconds and has no guest.

    E2B_COMPAT_CAPABILITIES                    what the target can do beside the facade, by the names of
                                               CAPABILITIES, with commas; unset is a cell's, `guest`. A case
                                               names what it needs and is skipped, with the reason, without it
    AGENTRUN_E2B_SIM_URL                       the simulator's routes (`clock`, `native`, `rate`, `refusals`)
    AGENTRUN_E2B_OTHER_KEY, AGENTRUN_E2B_REVOKED_KEY   keys of another and of a revoked tenant (`tenants`)

    E2B_API_URL, E2B_API_KEY, E2B_DOMAIN       the facade, a key of the tenant that owns the templates, the
                                               SDK domain (`<port>-<sandbox>.<domain>` reaches a guest port)
    E2B_COMPAT_TEMPLATE                        a template whose start runs the SDK daemon (envd)
    E2B_COMPAT_PLAIN_TEMPLATE                  a template that runs no daemon
    E2B_COMPAT_SNAPSHOT_TEMPLATE               a template with a startup snapshot (optional)
    E2B_COMPAT_REACH_V4, E2B_COMPAT_REACH_V6   `<addr>:80` a guest reaches, per family the guests have;
                                               what listens there answers no 403, the node's own refusal
    E2B_COMPAT_VOLUME, E2B_COMPAT_VOLUME_QUERY a provider volume `<provider>://<volume>[/<subpath>]` and its
                                               options (`secret=…&access=…&cache=…`)
    E2B_COMPAT_USER                            the guest user commands run as; unset is the SDK's default
    E2B_COMPAT_RUN                             a label value every sandbox of the run carries
    AGENTRUN_API_URL, AGENTRUN_TENANT_TOKEN_FILE  the native API, for what the facade does not mint: a ticket
                                               for a guest port other than the daemon's
    SSL_CERT_FILE                              the CA of the TLS front of `*.<E2B_DOMAIN>`
"""

import datetime
import json
import os
import ssl
import time
import urllib.error
import urllib.request


def env(name):
    return os.environ.get(name) or None


REQUIRED = ("E2B_API_URL", "E2B_API_KEY", "E2B_DOMAIN", "E2B_COMPAT_TEMPLATE", "E2B_COMPAT_PLAIN_TEMPLATE")
API_URL = (env("E2B_API_URL") or "").rstrip("/")
DOMAIN = env("E2B_DOMAIN")
TEMPLATE = env("E2B_COMPAT_TEMPLATE")
PLAIN_TEMPLATE = env("E2B_COMPAT_PLAIN_TEMPLATE")
SNAPSHOT_TEMPLATE = env("E2B_COMPAT_SNAPSHOT_TEMPLATE")
USER = env("E2B_COMPAT_USER")
RUN = ("e2b-conformance", env("E2B_COMPAT_RUN") or "unnamed")


# What a target may be able to do beside the facade itself.
CAPABILITIES = {
    "guest": "a guest runs behind each sandbox, so commands, files, ports and mounts are real",
    "clock": "the run moves the target's clock, so a deadline passes at once",
    "native": "the run reads the native creates and records behind the facade",
    "tenants": "the run holds the keys of another tenant and of a revoked one",
    "rate": "the run sets the verdict of the tenant's rate limit",
    "refusals": "the run has the native side refuse a call",
}
HAS = frozenset((env("E2B_COMPAT_CAPABILITIES") or "guest").split(","))


def known(names):
    """`names`, each of which is a capability: a misspelled one would skip its case for ever."""
    unknown = sorted(set(names) - set(CAPABILITIES))
    if unknown:
        raise ValueError(f"no such capability: {', '.join(unknown)} (one of {', '.join(CAPABILITIES)})")
    return names


known(HAS)


def needs(*capabilities):
    """Marks a case that runs only where the target has every one of `capabilities`."""

    def mark(case):
        case.needs = known(capabilities)
        return case

    return mark


def lacks(case):
    """Why the target cannot serve `case`; None where it can."""
    absent = [name for name in getattr(case, "needs", ()) if name not in HAS]
    return "; ".join(f"needs `{name}`: {CAPABILITIES[name]}" for name in absent) or None


def missing():
    required = list(REQUIRED)
    if HAS & {"clock", "native", "rate", "refusals"}:
        required.append("AGENTRUN_E2B_SIM_URL")
    if "tenants" in HAS:
        required += ["AGENTRUN_E2B_OTHER_KEY", "AGENTRUN_E2B_REVOKED_KEY"]
    return [name for name in required if not env(name)]


def reach(family):
    """`(host, port)` a guest of the family should reach, or None where the run names none."""
    text = env(f"E2B_COMPAT_REACH_{family}")
    if not text:
        return None
    host, _, port = text.rpartition(":")
    return host.strip("[]"), int(port)


# ---------------------------------------------------------------- checks


class Failed(Exception):
    pass


class Skip(Exception):
    """A case the target cannot serve, with the reason."""


def unported(what):
    """A case whose feature the cell does not have yet fails, naming the located cause: a skip would count
    it as not run, and the gap would pass unseen."""
    raise Failed(f"not yet ported: {what}")


def check(condition, message):
    if not condition:
        raise Failed(message)


def equal(actual, expected, what):
    if actual != expected:
        raise Failed(f"{what}: {actual!r}, expected {expected!r}")


def near(actual, expected, what, slack=15):
    if abs(actual - expected) > slack:
        raise Failed(f"{what}: {actual:.0f}, expected {expected} within {slack}")


def raises(exception, call, prefix=None, exactly=False):
    """Runs `call`, which must raise `exception` (that class or a subclass; `exactly` that class), whose text
    starts with `prefix` where one is given; answers the exception."""
    try:
        call()
    except Exception as error:  # noqa: BLE001
        if not isinstance(error, exception) or (exactly and type(error) is not exception):
            raise Failed(f"raised {type(error).__name__}({error}), expected {exception.__name__}") from error
        if prefix is not None and not str(error).startswith(prefix):
            raise Failed(f"{type(error).__name__}({error}) does not start with {prefix!r}") from error
        return error
    raise Failed(f"no {exception.__name__} was raised")


def eventually(probe, secs, every=1.0):
    """Polls `probe` until it answers something true or `secs` pass; answers its last answer."""
    deadline = time.monotonic() + secs
    while True:
        answer = probe()
        if answer or time.monotonic() >= deadline:
            return answer
        time.sleep(every)


def settles(probe, expected, what, secs=15):
    """`probe` answers `expected` within `secs`: a cell's lists and states settle, they are not instant."""
    if not eventually(lambda: probe() == expected, secs):
        equal(probe(), expected, what)


def now():
    """The target's time: the simulator's where it has a clock of its own."""
    if "clock" in HAS:
        return datetime.datetime.fromtimestamp(sim("GET", "/_sim/now")["now_ms"] / 1000, tz=datetime.timezone.utc)
    return datetime.datetime.now(datetime.timezone.utc)


def pass_time(seconds):
    """Moves a clock the run can move past `seconds`; on a cell the case's own poll waits for them."""
    if "clock" in HAS:
        sim("POST", "/_sim/advance", {"ms": int(seconds * 1000)})


def left(end_at):
    """Seconds from now to an SDK deadline."""
    return (end_at - now()).total_seconds()


# ---------------------------------------------------------------- sandboxes of the run

made = []


def labels(**extra):
    """The metadata a sandbox of the run carries: `extra` and the run's own label."""
    return {**extra, RUN[0]: RUN[1]}


def create(template=None, metadata=None, **options):
    """`Sandbox.create` of the run: the sandbox carries the run's label and is killed after its case, so a
    create a case expected to be refused leaks nothing when it is not."""
    from e2b import Sandbox

    sbx = Sandbox.create(template or TEMPLATE, metadata=labels(**(metadata or {})), **options)
    made.append(sbx.sandbox_id)
    return sbx


def reap():
    """Kills every sandbox the case made; answers those whose kill failed."""
    from e2b import Sandbox

    failed = []
    while made:
        sandbox_id = made.pop()
        try:
            Sandbox.kill(sandbox_id)
        except Exception as error:  # noqa: BLE001
            failed.append(f"{sandbox_id} ({type(error).__name__}: {error})")
    return failed


# ---------------------------------------------------------------- plain HTTP


def _opener():
    # Never a proxy: every call goes straight to the cell, as the SDK's would with the proxy variables unset.
    context = ssl.create_default_context(cafile=env("SSL_CERT_FILE"))
    return urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=context))


def http(method, url, headers=None, body=None, timeout=30):
    """One request; answers `(status, body bytes)`, an error status included."""
    data = None if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
    request = urllib.request.Request(url, data=data, method=method, headers=dict(headers or {}))
    if data is not None:
        request.add_header("content-type", "application/json")
    try:
        with _opener().open(request, timeout=timeout) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def facade(method, path, key=None, body=None):
    """A raw call of the facade; `key` None sends no key."""
    headers = {} if key is None else {"X-API-Key": key}
    return http(method, API_URL + path, headers, body)


def native_configured():
    return bool(env("AGENTRUN_API_URL") and env("AGENTRUN_TENANT_TOKEN_FILE"))


def native(method, path, body=None):
    """A call of the native API as the tenant; answers `(status, JSON or None)`."""
    with open(os.environ["AGENTRUN_TENANT_TOKEN_FILE"], encoding="utf-8") as handle:
        token = handle.read().strip()
    url = os.environ["AGENTRUN_API_URL"].rstrip("/") + path
    status, text = http(method, url, {"Authorization": f"Bearer {token}"}, body)
    try:
        return status, json.loads(text) if text else None
    except ValueError:
        return status, None


# ---------------------------------------------------------------- the simulator


def sim(method, path, body=None):
    """A call of the simulator's routes; answers its JSON, None where it has no such thing."""
    status, text = http(method, env("AGENTRUN_E2B_SIM_URL").rstrip("/") + path, None, body)
    check(status < 500, f"{method} {path} answered {status}")
    return json.loads(text) if text and status < 300 else None

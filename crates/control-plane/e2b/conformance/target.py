"""What a conformance run targets, as its environment addresses it, and the checks every suite uses: a cell, or
the facade over the simulated backend, which answers in seconds and has no guest.

    E2B_COMPAT_CAPABILITIES                    what the target can do beside the facade, by the names of
                                               CAPABILITIES, with commas; unset is `guest`. A case names what it
                                               needs and is skipped without it, which is the one way to skip a case.
                                               A capability without its variables is refused, and the other way round
    AGENTRUN_E2B_SIM_URL                       the simulator's routes (`clock`, `native`, `rate`, `refusals`)
    AGENTRUN_E2B_OTHER_KEY, AGENTRUN_E2B_REVOKED_KEY   keys of another and of a revoked tenant (`tenants`)

    E2B_API_URL, E2B_API_KEY, E2B_DOMAIN       the facade, a key of the tenant that owns the templates, the
                                               SDK domain (`<port>-<sandbox>.<domain>` reaches a guest port)
    E2B_COMPAT_TEMPLATE                        a template whose start runs the SDK daemon (envd)
    E2B_COMPAT_PLAIN_TEMPLATE                  a template that runs no daemon
    E2B_COMPAT_SNAPSHOT_TEMPLATE               a template with a startup snapshot (`snapshot`)
    E2B_COMPAT_REACH_V4, E2B_COMPAT_REACH_V6   `<addr>:80` a guest reaches, per family the guests have (`ipv4`,
                                               `ipv6`); what listens there answers no 403, the node's own refusal
    E2B_COMPAT_VOLUME, E2B_COMPAT_VOLUME_QUERY a provider volume `<provider>://<volume>[/<subpath>]` (`volume`, and
                                               `volume-write` where it takes writes) and its options
                                               (`secret=…&access=…&cache=…`)
    E2B_COMPAT_USER                            the guest user commands run as; unset is the SDK's default
    E2B_COMPAT_RUN                             a label value every sandbox of the run carries
    AGENTRUN_API_URL, AGENTRUN_TENANT_TOKEN_FILE  the native API, for what the facade does not offer: a ticket
                                               for any guest port and time, how a create was served, an archived
                                               pause (`native-api`, and `archive` where the tenant has an archive)
    SSL_CERT_FILE                              the CA of the TLS front of `*.<E2B_DOMAIN>`
"""

import datetime
import json
import os
import secrets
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
    "snapshot": "the run has a template with a startup snapshot",
    "ipv4": "the guests reach an IPv4 address that the run names",
    "ipv6": "the guests reach an IPv6 address that the run names",
    "volume": "the cell serves a provider volume",
    "volume-write": "the provider volume takes writes",
    "native-api": "the run may call the native API as the tenant",
    "archive": "the tenant has an archive for its paused sandboxes",
    "file-metadata": "the SDK's daemon keeps what an upload says of a file, as release 0.8.0 does and 0.5.28 does not",
}
# The variables that say where a capability is.
WHERE = {
    "snapshot": ("E2B_COMPAT_SNAPSHOT_TEMPLATE",),
    "ipv4": ("E2B_COMPAT_REACH_V4",),
    "ipv6": ("E2B_COMPAT_REACH_V6",),
    "volume": ("E2B_COMPAT_VOLUME",),
    "native-api": ("AGENTRUN_API_URL", "AGENTRUN_TENANT_TOKEN_FILE"),
    "tenants": ("AGENTRUN_E2B_OTHER_KEY", "AGENTRUN_E2B_REVOKED_KEY"),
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
    """Marks a case that runs only where the target has every one of `capabilities`, beside those it is marked with."""

    def mark(case):
        case.needs = tuple(dict.fromkeys(known(capabilities) + getattr(case, "needs", ())))
        return case

    return mark


def lacks(case):
    """The capabilities `case` needs and the target does not have."""
    return [name for name in getattr(case, "needs", ()) if name not in HAS]


def missing():
    """What the environment lacks, and what it names with no capability that uses it: cases of it would be skipped
    with nobody the wiser."""
    required = list(REQUIRED)
    if HAS & {"clock", "native", "rate", "refusals"}:
        required.append("AGENTRUN_E2B_SIM_URL")
    for name, variables in WHERE.items():
        required += variables if name in HAS else ()
    problems = [f"{name} is unset" for name in required if not env(name)]
    problems += [
        f"{variable} is set and the target does not claim `{name}`"
        for name, variables in WHERE.items()
        for variable in variables
        if name not in HAS and env(variable)
    ]
    return problems


def reach(family):
    """`(host, port)` a guest of the family (`V4`, `V6`) should reach."""
    host, _, port = env(f"E2B_COMPAT_REACH_{family}").rpartition(":")
    return host.strip("[]"), int(port)


# ---------------------------------------------------------------- checks


class Failed(Exception):
    pass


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
    """One request; answers `(status, body bytes)`, an error status included. A body is JSON unless `headers` say
    what it is."""
    data = None if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
    request = urllib.request.Request(url, data=data, method=method, headers=dict(headers or {}))
    if data is not None and not request.has_header("Content-type"):
        request.add_header("Content-type", "application/json")
    try:
        with _opener().open(request, timeout=timeout) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


def facade(method, path, key=None, body=None):
    """A raw call of the facade; `key` None sends no key."""
    headers = {} if key is None else {"X-API-Key": key}
    return http(method, API_URL + path, headers, body)


def native(method, path, body=None):
    """A call of the native API as the tenant; answers `(status, JSON or None)`."""
    with open(os.environ["AGENTRUN_TENANT_TOKEN_FILE"], encoding="utf-8") as handle:
        token = handle.read().strip()
    url = os.environ["AGENTRUN_API_URL"].rstrip("/") + path
    headers = {"Authorization": f"Bearer {token}", "Idempotency-Key": f"conformance-{secrets.token_hex(8)}"}
    status, text = http(method, url, headers, body)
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

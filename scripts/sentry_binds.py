"""The argument words by which a sentry takes host directories at the same place in its view.

    from sentry_binds import binds
    binds("/sentry/agentrun-sentry", "/", "/tmp")   # ["--bind", "/", "/", "--bind", "/tmp", "/tmp"]

The current sentry takes `--bind SRC DEST`. An older build, such as a reference sentry or a
second arm of the performance comparison, takes `--mount DIR:PATH`. Each binary's usage is asked
once (`--help`, 20 s) and the form follows whether it names `--bind `. A binary whose usage cannot
be read is taken to be current. This module is copied beside each guest runner, which imports it
from its own directory; scripts/sentry-binds.sh is the same for the shell runners.

Standard library only.
"""

import subprocess

_NAMED = {}


def binds(binary, *paths):
    if binary not in _NAMED:
        try:
            usage = subprocess.run([binary, "--help"], capture_output=True, text=True, timeout=20)
            _NAMED[binary] = "--bind " in usage.stdout + usage.stderr
        except (OSError, subprocess.SubprocessError):
            _NAMED[binary] = True
    named = _NAMED[binary]
    return [w for p in paths for w in (["--bind", p, p] if named else ["--mount", p + ":" + p])]

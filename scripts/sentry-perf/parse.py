"""Read a case's metric, its further figures and its client errors from a run's output.

Shared by guest_bench.py (while it measures, in the guest) and baseline.py (when it reads kept
outputs again on the host). Standard library only; Python 3.8 or later.
"""

import json
import re

# A second group of a `more` regex names the unit the tool printed; it and the figure's unit are
# one of these, else the figure is none.
TIME_UNITS = {"ns": 1e-9, "us": 1e-6, "ms": 1e-3, "s": 1.0, "m": 60.0, "h": 3600.0}

CLIENT_ERRORS = re.compile(r"Socket errors:.*|Non-2xx.*|Failed requests:\s+[1-9]\d*")
WRK_SOCKET_ERRORS = re.compile(r"Socket errors: connect (\d+), read (\d+), write (\d+), timeout (\d+)")


def first_json(out):
    """The first JSON object of the output, decoded from its first `{`; None when there is none."""
    start = out.find("{")
    if start < 0:
        return None
    try:
        value, _ = json.JSONDecoder().raw_decode(out[start:])
    except ValueError:
        return None
    return value


def lookup(value, path):
    """A path into decoded JSON: split at `/` when the path holds one (for keys with a dot), else at `.`.

    A part names a list's index when the value there is a list."""
    parts = path.split("/") if "/" in path else path.split(".")
    for part in parts:
        if isinstance(value, list):
            value = value[int(part)]
        elif isinstance(value, dict):
            value = value[part]
        else:
            raise KeyError(part)
    return value


def parse_metric(case, out):
    """The case's primary metric times its scale, or None when the output lacks it."""
    scale = float(case.get("scale", 1))
    try:
        if case.get("regex"):
            m = re.search(case["regex"], out)
            return float(m.group(1)) * scale if m else None
        if case.get("json"):
            data = first_json(out)
            if data is None:
                return None
            return float(lookup(data, case["json"])) * scale
    except (KeyError, IndexError, TypeError, ValueError):
        return None
    return None


def client_errors(case, out):
    """Error lines of a load client (wrk, ab). With client_timeouts = "figure" a wrk line whose
    connect, read and write counts are all zero is a figure of the run, not an error."""
    errors = [m.group(0) for m in CLIENT_ERRORS.finditer(out)]
    if case.get("client_timeouts") == "figure":
        kept = []
        for line in errors:
            m = WRK_SOCKET_ERRORS.search(line)
            if m and m.group(1) == m.group(2) == m.group(3) == "0":
                continue
            kept.append(line)
        errors = kept
    return errors


def parse_more(case, out):
    """{name: {"value", "unit"}} of the case's further figures, each times its scale.

    A regex figure that the output lacks is its default times the scale, else None. With a second
    group the figure is converted from the printed unit to the figure's unit; a second group that
    did not match, or a unit outside TIME_UNITS, gives None. A json figure without JSON in the
    output, or without the path, is None."""
    figures = {}
    for spec in case.get("more", []) or []:
        name, unit = spec.get("name"), spec.get("unit", "")
        value = None
        try:
            scale = float(spec.get("scale", 1))
            if spec.get("regex"):
                m = re.search(spec["regex"], out)
                if m:
                    value = float(m.group(1))
                    if m.re.groups >= 2:
                        value = value * TIME_UNITS[m.group(2)] / TIME_UNITS[unit]
                    value *= scale
                elif "default" in spec:
                    value = float(spec["default"]) * scale
            elif spec.get("json"):
                data = first_json(out)
                if data is not None:
                    value = float(lookup(data, spec["json"])) * scale
        except (KeyError, IndexError, TypeError, ValueError):
            value = None
        figures[name] = {"value": value, "unit": unit}
    return figures

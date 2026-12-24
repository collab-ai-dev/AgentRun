#!/usr/bin/env python3
"""The E2B SDK conformance suite: every case of the control-plane, translation, data-plane and volume suites, run
through the official Python SDK (the qualified release) against a target. The target is a cell, with its ingress
behind a TLS front of `*.<E2B_DOMAIN>` for the data plane, or the facade over the simulated backend, against which
the same files run in seconds; it names what it is able to do, and a case that needs more is skipped there.

    run.py [-v] [--results FILE] [--only TEXT]

    -v              each case's traceback where it raised something other than a failed check
    --results FILE  one row per case: `<suite>.<case>\t<ok|skip|FAIL>\t<detail>`
    --only TEXT     only the cases whose `<suite>.<case>` holds TEXT

The target is addressed by the environment (`target.py` names every variable). Refused, with status 2, when
E2B_SANDBOX_URL is set (the SDK would send every daemon call there, past the ingress), when a required
variable is missing, and when the installed SDK is not the qualified release unless
AGENTRUN_E2B_SDK_CANDIDATE=1.

One line a case, then `e2b conformance: P of T cases passed`, T counting the cases that ran (a skipped case
did not); the exit status is non-zero unless every case that ran passed and at least one ran. A case the
target cannot serve is a skip with its reason, never a pass; a case that needs a capability nobody knows ends the run.
"""

import argparse
import importlib
import importlib.metadata
import os
import sys
import time
import traceback

QUALIFIED = "2.26.0"
SUITES = ("control_plane", "translation", "data_plane", "volumes")
HERE = os.path.dirname(os.path.abspath(__file__))


def refuse(message):
    print(f"refused: {message}", flush=True)
    sys.exit(2)


if os.environ.get("E2B_SANDBOX_URL"):
    refuse("E2B_SANDBOX_URL is set: the SDK would send every daemon call there, past the ingress")
try:
    INSTALLED = importlib.metadata.version("e2b")
except importlib.metadata.PackageNotFoundError:
    refuse("the e2b package is not installed")
if INSTALLED != QUALIFIED and os.environ.get("AGENTRUN_E2B_SDK_CANDIDATE") != "1":
    refuse(f"e2b=={INSTALLED} is not the qualified release {QUALIFIED} (set AGENTRUN_E2B_SDK_CANDIDATE=1 to qualify it)")

# The suites sit beside the runner; an isolated interpreter (-I) does not put this directory on the path.
sys.path.insert(0, HERE)
import target  # noqa: E402

if target.missing():
    refuse("the target is not named: " + ", ".join(target.missing()) + " unset")


def cases(only):
    for suite in SUITES:
        module = importlib.import_module(f"test_{suite}")
        for case in module.CASES:
            name = f"{suite}.{case.__name__[len('case_'):]}"
            if only is None or only in name:
                yield name, case


def one_line(text):
    return " ".join(str(text).split())


def run_case(case, verbose):
    """Runs one case and kills what it made; answers its verdict and detail."""
    started = time.monotonic()
    verdict, detail = "ok", ""
    try:
        lacking = target.lacks(case)
        if lacking:
            raise target.Skip(lacking)
        note = case()
        detail = note or ""
    except target.Skip as skip:
        verdict, detail = "skip", str(skip)
    except target.Failed as failed:
        verdict, detail = "FAIL", str(failed)
    except Exception as error:  # noqa: BLE001
        verdict, detail = "FAIL", f"{type(error).__name__}: {error}"
        if verbose:
            traceback.print_exc()
    finally:
        try:
            unkilled = target.reap()
        except Exception as error:  # noqa: BLE001
            unkilled = [f"the reap itself failed: {type(error).__name__}: {error}"]
    if unkilled and verdict != "FAIL":
        # A case that leaves a sandbox behind costs the cell its room: a failure of the case.
        verdict, detail = "FAIL", f"{detail}; " if detail else ""
        detail += "sandboxes it made were not killed: " + ", ".join(unkilled)
    elif unkilled:
        detail += "; sandboxes it made were not killed: " + ", ".join(unkilled)
    elapsed = time.monotonic() - started
    if verdict == "ok":
        detail = f"{elapsed:.1f} s" + (f"; {detail}" if detail else "")
    return verdict, one_line(detail)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("-v", "--verbose", action="store_true")
    parser.add_argument("--results", metavar="FILE")
    parser.add_argument("--only", metavar="TEXT")
    args = parser.parse_args()

    print(f"e2b conformance: e2b=={INSTALLED} against {target.API_URL}, domain {target.DOMAIN}", flush=True)
    results = open(args.results, "w", encoding="utf-8") if args.results else None
    counts = {"ok": 0, "skip": 0, "FAIL": 0}
    try:
        for name, case in cases(args.only):
            verdict, detail = run_case(case, args.verbose)
            counts[verdict] += 1
            print(f"{verdict:<4} {name}" + (f": {detail}" if detail else ""), flush=True)
            if results:
                results.write(f"{name}\t{verdict}\t{detail.replace(chr(9), ' ')}\n")
                results.flush()
    finally:
        if results:
            results.close()
    ran = counts["ok"] + counts["FAIL"]
    print(f"e2b conformance: {counts['ok']} of {ran} cases passed ({counts['skip']} skipped; e2b=={INSTALLED})", flush=True)
    return 0 if ran > 0 and counts["FAIL"] == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

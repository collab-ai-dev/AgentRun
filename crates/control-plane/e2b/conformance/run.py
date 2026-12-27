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
did not); the exit status is non-zero unless every case that ran passed and at least one ran. A case is
skipped only for a capability that the target does not claim, and the run says how many each one cost. The number of
cases is recorded here: a case that is lost, or written and not registered, ends the run before its first one. The last
line of a run with --only is `partial run`, which no qualification takes.
"""

import argparse
import importlib
import importlib.metadata
import os
import re
import sys
import time
import traceback

SUITES = ("control_plane", "translation", "data_plane", "daemon", "volumes")
TOTAL = 97  # the cases of every suite; change it with a case
HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "requirements.txt"), encoding="utf-8") as pins:
    QUALIFIED = re.search(r"(?m)^e2b==(\S+)", pins.read()).group(1)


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
    refuse("the target is not named: " + "; ".join(target.missing()))


def registered():
    """Every case of every suite by its name, in the order of the suites."""
    every = []
    for suite in SUITES:
        module = importlib.import_module(f"test_{suite}")
        written = {name for name in vars(module) if name.startswith("case_")}
        unregistered = written - {case.__name__ for case in module.CASES}
        if unregistered:
            refuse(f"test_{suite}.py does not register {', '.join(sorted(unregistered))}")
        every += [(f"{suite}.{case.__name__.removeprefix('case_')}", case) for case in module.CASES]
    if len(every) != TOTAL or len({name for name, _ in every}) != TOTAL:
        refuse(f"the suites hold {len(every)} cases and {TOTAL} are recorded: change TOTAL with a case")
    return every


def one_line(text):
    return " ".join(str(text).split())


def run_case(case, verbose):
    """Runs one case and kills what it made; answers its verdict and detail."""
    started = time.monotonic()
    verdict, detail = "ok", ""
    try:
        detail = case() or ""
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

    every = registered()
    chosen = [(name, case) for name, case in every if (args.only or "") in name]
    print(f"e2b conformance: e2b=={INSTALLED} against {target.API_URL}, domain {target.DOMAIN}", flush=True)
    results = open(args.results, "w", encoding="utf-8") if args.results else None
    counts = {"ok": 0, "skip": 0, "FAIL": 0}
    absent = {}
    try:
        for name, case in chosen:
            lacking = target.lacks(case)
            for capability in lacking:
                absent[capability] = absent.get(capability, 0) + 1
            verdict, detail = ("skip", "needs " + ", ".join(lacking)) if lacking else run_case(case, args.verbose)
            counts[verdict] += 1
            print(f"{verdict:<4} {name}" + (f": {detail}" if detail else ""), flush=True)
            if results:
                results.write(f"{name}\t{verdict}\t{detail.replace(chr(9), ' ')}\n")
                results.flush()
    finally:
        if results:
            results.close()
    for capability, skipped in sorted(absent.items()):
        print(f"not claimed: `{capability}` ({target.CAPABILITIES[capability]}): {skipped} cases", flush=True)
    ran = counts["ok"] + counts["FAIL"]
    print(f"e2b conformance: {counts['ok']} of {ran} cases passed ({counts['skip']} skipped; e2b=={INSTALLED})", flush=True)
    if args.only:
        print("partial run", flush=True)
    return 0 if ran > 0 and counts["FAIL"] == 0 else 1


if __name__ == "__main__":
    sys.exit(main())

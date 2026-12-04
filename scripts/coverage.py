#!/usr/bin/env python3
"""Line coverage of the workspace's tests, by crate and by module.

Usage:
    python3 scripts/coverage.py [--jobs N] [--test-threads N] [--target-dir DIR]
                                [--package NAME ...] [--exclude NAME ...]
                                [--report-only] [--worst N] [--json FILE] [--html DIR]

Runs `cargo llvm-cov` over the workspace's tests once (an instrumented build of every crate and
every test target), then prints line coverage by crate, the workspace's total, and the modules
with the most uncovered lines. `--report-only` reads the profile data of an earlier run instead of
running the tests again. Not a verification gate: it measures, it does not judge.

Needs `cargo-llvm-cov` and the `llvm-tools-preview` component of the pinned toolchain:

    rustup component add llvm-tools-preview
    cargo install cargo-llvm-cov --locked

Standard library only.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
from collections import defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def fail(message):
    print(f"coverage: {message}", file=sys.stderr)
    sys.exit(1)


def crate_of(path):
    """The workspace crate a source file belongs to (`crates/<domain>/<crate>`, `sdks/rust`)."""
    rel = os.path.relpath(path, ROOT)
    parts = rel.split(os.sep)
    if parts[0] == "crates" and len(parts) > 3:
        return f"{parts[1]}/{parts[2]}"
    if parts[0] == "sdks" and len(parts) > 2:
        return f"sdks/{parts[1]}"
    return None


def is_test_source(path):
    """A test file: a sibling `*.test.rs`, or anything under a crate's `tests/`."""
    rel = os.path.relpath(path, ROOT).split(os.sep)
    return path.endswith(".test.rs") or (len(rel) > 3 and rel[3] in ("tests", "benches"))


def run_tests(args, env):
    command = ["cargo", "llvm-cov", "--no-report", "--locked", "-j", str(args.jobs)]
    if args.package:
        for name in args.package:
            command += ["-p", name]
    else:
        command.append("--workspace")
        for name in args.exclude:
            command += ["--exclude", name]
    command += ["--", f"--test-threads={args.test_threads}"]
    print("coverage: " + " ".join(command), flush=True)
    status = subprocess.run(command, cwd=ROOT, env=env).returncode
    if status != 0:
        # A failed test still leaves the profile data of every test that ran.
        print(f"coverage: the tests exited with {status}; reporting what ran", flush=True)
    return status


def export(env):
    out = subprocess.run(
        ["cargo", "llvm-cov", "report", "--json"],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
    )
    if out.returncode != 0:
        fail(f"the report failed:\n{out.stderr}")
    return json.loads(out.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--test-threads", type=int, default=2)
    parser.add_argument("--target-dir", help="CARGO_TARGET_DIR of the instrumented build")
    parser.add_argument("--package", action="append", default=[], help="measure only these")
    parser.add_argument("--exclude", action="append", default=[], help="leave these out")
    parser.add_argument("--report-only", action="store_true")
    parser.add_argument("--worst", type=int, default=20, help="modules listed last")
    parser.add_argument("--json", help="write the per-crate and per-module figures here")
    parser.add_argument("--html", help="also write the HTML report into this directory")
    args = parser.parse_args()

    if shutil.which("cargo-llvm-cov") is None:
        fail("cargo-llvm-cov is not installed (see this script's help)")
    env = dict(os.environ, LC_ALL="C")
    if args.target_dir:
        env["CARGO_TARGET_DIR"] = args.target_dir
    # Coverage needs no debug information; leaving it out keeps the build a third the size.
    env.setdefault("CARGO_PROFILE_DEV_DEBUG", "0")
    env.setdefault("CARGO_PROFILE_TEST_DEBUG", "0")

    status = 0
    if not args.report_only:
        status = run_tests(args, env)
    data = export(env)

    crates = defaultdict(lambda: [0, 0])
    modules = []
    for unit in data.get("data", []):
        for entry in unit.get("files", []):
            path = entry["filename"]
            crate = crate_of(path)
            if crate is None or is_test_source(path):
                continue
            lines = entry["summary"]["lines"]
            count, covered = lines["count"], lines["covered"]
            crates[crate][0] += count
            crates[crate][1] += covered
            if count:
                modules.append((count - covered, covered / count, count, path))

    total = [sum(c[0] for c in crates.values()), sum(c[1] for c in crates.values())]
    print()
    print(f"{'crate':<36} {'lines':>8} {'covered':>8} {'%':>7}")
    for crate, (count, covered) in sorted(crates.items(), key=lambda kv: kv[1][1] / max(kv[1][0], 1)):
        percent = 100.0 * covered / count if count else 100.0
        print(f"{crate:<36} {count:>8} {covered:>8} {percent:>6.1f}%")
    percent = 100.0 * total[1] / total[0] if total[0] else 0.0
    print(f"{'workspace':<36} {total[0]:>8} {total[1]:>8} {percent:>6.1f}%")

    print()
    print(f"the {args.worst} modules with the most uncovered lines:")
    modules.sort(key=lambda m: (-m[0], m[1]))
    for missed, ratio, count, path in modules[: args.worst]:
        rel = os.path.relpath(path, ROOT)
        print(f"  {missed:>6} of {count:>6} uncovered ({100.0 * ratio:5.1f}% covered)  {rel}")

    if args.json:
        with open(args.json, "w") as out:
            json.dump(
                {
                    "crates": {k: {"lines": v[0], "covered": v[1]} for k, v in crates.items()},
                    "modules": [
                        {"path": os.path.relpath(p, ROOT), "lines": n, "uncovered": m}
                        for m, _, n, p in modules
                    ],
                    "total": {"lines": total[0], "covered": total[1]},
                },
                out,
                indent=1,
            )
    if args.html:
        subprocess.run(
            ["cargo", "llvm-cov", "report", "--html", "--output-dir", args.html],
            cwd=ROOT,
            env=env,
            check=False,
        )
    return 1 if status else 0


if __name__ == "__main__":
    sys.exit(main())

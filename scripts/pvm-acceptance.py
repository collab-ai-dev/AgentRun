#!/usr/bin/env python3
"""The report of what only a PVM host can show, a JSON object a line, for the release scenario `r3.pvm`.

usage: scripts/pvm-acceptance.py --agentrund BIN --config FILE --hardware-kernel VMLINUX
         --regression DIR --bench FILE [--also FILE]... --output FILE

Run it on the PVM host, as root, after these two:

  scripts/regression.sh --drills guest-health,capture-trim,paged-device,class,scratch-disk --report-dir DIR
  agentrun-bench-kvm-guest ... --output FILE

  --hardware-kernel VMLINUX   a guest kernel of hardware KVM, which the node must refuse here
  --also FILE                 lines of the checks that no script takes, each written by who took it

A line is {"drill", "status", "detail"}: `pass`, `fail`, or `not-run` for a check that nothing here
shows. The scenario passes only where every line passes, so a check that was left out is seen. The
exit status is 0 where every line passes, else 1.

Then: AGENTRUN_ACCEPTANCE_PVM_DRILLS=FILE cargo test --locked -p agentrun-bench --test acceptance \\
        -- --backend firecracker --require r3.pvm
"""

import argparse
import csv
import json
import os
import re
import subprocess
import sys
import tempfile

# The drills whose guests meet shadow paging, of scripts/regression.sh.
DRILLS = ("guest-health", "capture-trim", "paged-device", "class", "scratch-disk")

# What takes two hosts, a second start of the host or a judgement, and what it must show.
BY_HAND = {
    "sentry": "a boot of a template of sentry guests is refused, and the answer names the kernel's missing switcher",
    "tsc": "a checkpoint taken at one TSC rate restores on a host of another, and the guest's clock goes on",
    "cpuid": "in the guest's user mode, CPUID says of leaves 1, 7 and 0xD what the guest's CPU template says",
    "registered-image": "a registered image boots, is prepared, starts from its restore and from warm stock",
    "two-kinds-of-nodes": "in a cell of a PVM node and a hardware node, each tenant's policy is held on every path",
    "full-memory": "an 8 GiB guest of many processes that fills its memory ends with no OOM event in its VMM's group",
}
MISSING_OPTIONS = ("CONFIG_PVM_GUEST=y", "CONFIG_X86_PIE=y")


def line(drill, status, detail):
    return {"drill": drill, "status": status, "detail": detail}


def verdict(drill, problems, passed):
    """A line that passes where there are no problems."""
    return line(drill, "fail", "; ".join(problems)) if problems else line(drill, "pass", passed)


def host_line(report):
    """The host as the node's own doctor sees it."""
    host = report.get("host", {})
    abi, meltdown = host.get("kvm_abi", ""), host.get("meltdown", "")
    problems = []
    if not report.get("passed"):
        refused = [row["capability"] for row in report.get("capabilities", []) if row.get("refused")]
        problems.append(f"the doctor refuses the host: {refused + report.get('refusals', [])}")
    if not abi.endswith("-pvm"):
        problems.append(f"the host's KVM is {abi or 'none'}, not a PVM host's")
    if not meltdown:
        problems.append("the report has no line on Meltdown")
    return verdict("host", problems, f"{abi}; meltdown: {meltdown}")


def refused_kernel_line(report):
    """The doctor's word on a node file that names a guest kernel of hardware KVM."""
    text = " ".join(report.get("refusals", []))
    lacks = [option for option in MISSING_OPTIONS if option not in text]
    problems = [f"the doctor does not refuse the kernel for {', '.join(lacks)}: {text or 'no refusal'}"] if lacks else []
    return verdict("hardware-kernel", problems, "refused, with both options named")


def drill_lines(rows):
    """The regression's rows on the drills."""
    found = {row["name"]: row for row in rows}
    lines = []
    for drill in DRILLS:
        row = found.get(drill)
        if row is None:
            lines.append(line(drill, "not-run", "the regression has no row of it"))
        else:
            lines.append(line(drill, "pass" if row["status"] == "PASS" else "fail", row["result"]))
    return lines


def bench_line(report):
    """The guest bench of this host."""
    modules = report.get("kvm", {}).get("modules", [])
    problems = [] if modules == ["kvm_pvm"] else [f"the guest bench ran under {modules}"]
    return verdict("kvm-guest", problems, f"{len(report.get('metrics', {}))} figures")


def with_kernel(text, kernel):
    """The node file `text` with another guest kernel for Firecracker."""
    section, lines, done = "", [], False
    for one in text.splitlines():
        header = re.match(r"\s*\[([^\[\]]+)\]", one)
        if header:
            section = header.group(1).strip()
        if section == "vmm.firecracker" and re.match(r"\s*kernel\s*=", one):
            one, done = f"kernel = {json.dumps(kernel)}", True
        lines.append(one)
    if not done:
        raise SystemExit("the node file names no vmm.firecracker.kernel")
    return "\n".join(lines) + "\n"


def by_hand(also):
    """The lines that were written by hand, and one for each check that nobody took."""
    taken = {one["drill"]: line(one["drill"], one["status"], one.get("detail", "")) for one in also}
    unknown = sorted(set(taken) - set(BY_HAND))
    if unknown:
        raise SystemExit(f"--also names no check of this host: {unknown}")
    return [taken.get(drill, line(drill, "not-run", what)) for drill, what in BY_HAND.items()]


def doctor(agentrund, config):
    done = subprocess.run([agentrund, "--doctor", "--json", "--config", config], capture_output=True, text=True)
    try:
        return json.loads(done.stdout)
    except ValueError as error:
        raise SystemExit(f"{agentrund} --doctor gave no report: {error}: {done.stderr.strip()[-400:]}") from error


def read_json(path):
    with open(path, encoding="utf-8") as text:
        return json.load(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    for name in ("agentrund", "config", "hardware-kernel", "regression", "bench", "output"):
        parser.add_argument(f"--{name}", required=True)
    parser.add_argument("--also", action="append", default=[])
    args = parser.parse_args()
    lines = [host_line(doctor(args.agentrund, args.config))]
    with open(args.config, encoding="utf-8") as text, tempfile.TemporaryDirectory() as work:
        other = os.path.join(work, "agentrund.toml")
        with open(other, "w", encoding="utf-8") as out:
            out.write(with_kernel(text.read(), os.path.abspath(args.hardware_kernel)))
        lines.append(refused_kernel_line(doctor(args.agentrund, other)))
    with open(os.path.join(args.regression, "regression.tsv"), encoding="utf-8") as table:
        names = ("name", "status", "seconds", "slot", "failed", "unported", "skipped", "result")
        lines += drill_lines(list(csv.DictReader(table, names, delimiter="\t", restval="")))
    lines.append(bench_line(read_json(args.bench)))
    also = []
    for path in args.also:
        with open(path, encoding="utf-8") as text:
            also += [json.loads(one) for one in text if one.strip()]
    lines += by_hand(also)
    with open(args.output, "w", encoding="utf-8") as out:
        for one in lines:
            out.write(json.dumps(one, ensure_ascii=False) + "\n")
            print(f"{one['status']:8} {one['drill']}: {one['detail']}")
    return 0 if all(one["status"] == "pass" for one in lines) else 1


if __name__ == "__main__":
    sys.exit(main())

#!/usr/bin/env bash
# With a 50-VM population on one egress worker, the next VM gets another worker and no existing
# execution changes owner.
#
#   egress-worker-capacity.sh CLI ENDPOINT TOKEN_FILE INSPECTOR NODE_DATA_DIR RUNTIME_DIR NET_UID OUTPUT
#
# INSPECTOR reads one worker's admissions from its management socket and prints one JSON line.
# OUTPUT gets the owners before and after and the sandbox created, which is deleted at the end
# whatever the verdict. Judged by its exit status; starts no node.
set -euo pipefail
export LC_ALL=C

if (( $# != 8 )); then
  echo "usage: egress-worker-capacity.sh CLI ENDPOINT TOKEN_FILE INSPECTOR NODE_DATA_DIR RUNTIME_DIR NET_UID OUTPUT" >&2
  exit 2
fi

exec python3 -I - "$@" <<'PY'
import glob
import json
import os
import re
import subprocess
import sys
import time

cli, endpoint, token_file, inspector, data_dir, runtime_dir, net_uid, output = sys.argv[1:9]
SANDBOX = re.compile(r"ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}")


def inventory():
    rows = []
    for record in sorted(glob.glob(os.path.join(data_dir, "egress-workers", "groups", "*.json"))):
        name = os.path.basename(record)[: -len(".json")].replace("-", "")
        socket_path = os.path.join(runtime_dir, "net", "e", name, "management.sock")
        try:
            done = subprocess.run([inspector, socket_path, net_uid], capture_output=True, text=True, timeout=10)
        except subprocess.TimeoutExpired:
            continue
        lines = done.stdout.strip().splitlines()
        # A worker that does not answer is skipped: a newly replenished spare may still be
        # starting, and a missing owner fails below.
        if done.returncode != 0 or not lines:
            continue
        rows.append(json.loads(lines[-1]))
    return rows


def owners(rows):
    result = {}
    for row in rows:
        worker = row["worker"]
        sandboxes = {admission["sandbox"] for admission in row.get("admissions", [])}
        assert len(sandboxes) <= worker["max_executions"], \
            f"worker {worker['id']} holds {len(sandboxes)} executions, above {worker['max_executions']}"
        for sandbox in sandboxes:
            assert sandbox not in result, "execution has two owners"
            result[sandbox] = worker["id"]
    return result


def tenant(*arguments, timeout=300):
    return subprocess.run([cli, "--endpoint", endpoint, "--token-file", token_file, *arguments],
                          stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=timeout)


before = owners(inventory())
workers = set(before.values())
assert len(before) == 50 and len(workers) == 1, \
    f"the population is {len(before)} sandboxes on {len(workers)} workers, not 50 on one"
old_worker = next(iter(workers))

answer = tenant("--attempts", "1", "sandbox", "create", "--template", "acceptance", "--mem-mib", "512")
found = SANDBOX.search(answer.stdout + answer.stderr)
assert found, f"the 51st create was refused: {(answer.stdout + answer.stderr).strip()}"
created = found.group(0)
try:
    after = {}
    deadline = time.monotonic() + 5
    while True:
        after = owners(inventory())
        if len(after) >= 51 or time.monotonic() >= deadline:
            break
        time.sleep(0.1)
    assert len(after) == 51 and created in after, \
        f"{len(after)} owners after the create, {'with' if created in after else 'without'} the new guest"
    for sandbox, worker in before.items():
        assert after.get(sandbox) == worker, "existing VM moved"
    assert after[created] != old_worker, "full worker accepted another VM"
    with open(output, "w") as handle:
        json.dump({"before": before, "after": after, "created": created}, handle, indent=2, sort_keys=True)
        handle.write("\n")
    print("the 51st VM uses another worker; all 50 existing owners remain unchanged")
finally:
    tenant("sandbox", "delete", created)
PY

#!/usr/bin/env python3
"""Tests of the cell drills' checks, without a cell: each check runs over a product that is sound and
over one that is broken in the way the check is there for. A check that passes on both shows nothing.

The functions are taken from the drills by name. What they ask of a cell is answered by stand-ins
that a case replaces to break the product."""

import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))
CELL = "managed-cell-acceptance.sh"
WARM = "managed-cell-warm-acceptance.sh"
BURST = "managed-cell-burst-acceptance.sh"
REPLICA = "replica-acceptance.sh"
FAULT = "managed-cell-fault-acceptance.sh"
DENSITY = "density-populations.sh"
TEMPLATE = "managed-template-acceptance.sh"

# What every case starts from. A wait asks a few times and never sleeps.
COMMON = r"""
acc_note() { printf '%s\n' "$*"; }
acc_now_ms() { echo "${now_ms:-0}"; }
acc_log_plain() { cat "$1"; }
mc_until() { shift; local i; for i in 1 2 3; do "$@" && return 0; done; return 1; }
last="${T}/last.json"
work="${T}"
report_dir="${T}"
api_url=http://api
first=sbx-first
nodes=1
node_ids=(node-a)
secrets="${T}"
api_log() { echo "${T}/api.log"; }
node_log() { echo "${T}/node.log"; }
node_stem() { echo node; }
node_toml() { echo node.toml; }
acc_metrics_url() { echo http://metrics; }
owner_index() { echo 0; }
mint_connect() { echo ticket; }
"""


def source(script):
    with open(os.path.join(SCRIPTS, script)) as handle:
        return handle.read()


def function(script, name):
    text = source(script)
    found = re.search(rf"^{re.escape(name)}\(\) \{{.* \}}$", text, re.M) or re.search(
        rf"^{re.escape(name)}\(\) \{{.*?^\}}$", text, re.M | re.S
    )
    if found is None:
        raise AssertionError(f"{script} has no function {name}")
    return found.group(0)


def required(schema):
    """The fields that the internal contract requires of `schema`."""
    contract = os.path.join(SCRIPTS, "..", "specs", "openapi", "internal.yaml")
    with open(contract) as handle:
        found = re.search(rf"^    {schema}:\n(?:      .*\n)*?      required: \[(.*)\]$", handle.read(), re.M)
    return [name.strip() for name in found.group(1).split(",")]


def unnamed(schema, text):
    """The required fields of `schema` that a body written as `text` does not name."""
    return [name for name in required(schema) if not re.search(rf"\b{name}\b", text)]


class Checks(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def write(self, name, text):
        with open(os.path.join(self.dir.name, name), "w") as handle:
            handle.write(text)

    def verdicts(self, script, names, stubs, body):
        """Runs `body` over the named functions and the stand-ins; answers its verdict lines."""
        library = [function("acceptance-lib.sh", name) for name in ("acc_expect", "acc_input_has")]
        library += [function(CELL, name) for name in ("jv", "jpy", "check", "status_is")]
        library.append('field() { jv "${last}" "$1"; }')
        taken = [function(script, name) for name in names]
        text = "\n".join(
            [f'T="{self.dir.name}"', f'source "{SCRIPTS}/drill-verdict.sh"', *library, COMMON]
            + taken
            + [stubs, body, ""]
        )
        self.write("case.sh", text)
        self.write("none.tsv", "# nothing\n")
        ran = subprocess.run(
            ["bash", os.path.join(self.dir.name, "case.sh")],
            env={"PATH": os.environ["PATH"], "ACC_UNPORTED_STEPS": f"{self.dir.name}/none.tsv"},
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(ran.stderr, "", ran.stdout)
        return [line for line in ran.stdout.splitlines() if line.startswith(("PASS ", "FAIL ", "SKIP ", "UNPORTED "))]

    def sound(self, lines):
        self.assertTrue(lines)
        self.assertEqual([line for line in lines if not line.startswith("PASS ")], [])

    def broken(self, lines, step):
        failed = [line for line in lines if line.startswith("FAIL ")]
        self.assertTrue(any(step in line for line in failed), f"{step!r} did not fail: {lines}")

    # -- names a guest resolves

    RESOLVE = ["resolves_now", "resolves_both", "resolves_eventually", "witness_logged"]

    def resolve(self, lookups, body):
        stubs = f'dns_asked=""\ndns_answers=""\nwitness_log="${{T}}/witness"\n: > "${{witness_log}}"\nsleep() {{ now_ms=60000; }}\n{lookups}'
        return self.verdicts(CELL, self.RESOLVE, stubs, body)

    WITNESS = r"""
witness() { # <name>: the witness hears the question over both transports
  printf '{"transport":"udp","family":4,"name":"%s"}\n{"transport":"tcp","family":4,"name":"%s"}\n' "$1" "$1" >> "${witness_log}"
}
"""

    def test_an_answer_out_of_a_cache_is_not_a_path_that_works(self):
        works = self.WITNESS + 'dns_lookups() { witness "$2"; echo "udp=9.9.9.53 tcp=9.9.9.53"; }'
        body = 'resolves_both "the create" id\nresolves_eventually "after the restart" id'
        self.sound(self.resolve(works, body))
        # The guest answers each name it was told once, and nothing leaves it any more.
        cached = self.WITNESS + r"""
dns_lookups() {
  if grep -qxF "$2" "${T}/cache" 2>/dev/null || [[ ! -e "${T}/cache" ]]; then
    echo "$2" >> "${T}/cache"; echo "udp=9.9.9.53 tcp=9.9.9.53"
  else
    echo "udp=gaierror tcp=TimeoutError"
  fi
}"""
        self.broken(self.resolve(cached, body), "after the restart")

    def test_the_witness_must_have_heard_this_question(self):
        body = 'resolves_both "the restore" id\ncheck "the witness logged it" eval "witness_logged udp 4 && witness_logged tcp 4"'
        heard = self.WITNESS + 'dns_lookups() { witness "$2"; echo "udp=9.9.9.53 tcp=9.9.9.53"; }'
        self.sound(self.resolve(heard, body))
        # Somebody else answers, and the log still holds a question of an earlier step.
        other = self.WITNESS + 'witness q0.dns-drill.test\ndns_lookups() { echo "udp=9.9.9.53 tcp=9.9.9.53"; }'
        self.broken(self.resolve(other, body), "the witness logged it")

    # -- a connection held through a restart

    def held(self, after):
        # A frame arrives each second; `after` is what the log says from the restart on.
        stubs = f"""
holder_pid=""
hold_connection() {{ printf '100.0 upgrade 101\\n101.0 hello_ack\\n' >> "$3"; }}
kill() {{ :; }}
stop_control() {{ :; }}
start_control() {{ :; }}
clock=110
date() {{ clock=$(( $(cat "${{T}}/clock" 2>/dev/null || echo 110) + 10 )); echo "${{clock}}" > "${{T}}/clock"; echo "${{clock}}.0"; }}
printf '{after}' > "${{T}}/after"
mc_until() {{ shift; "$@" && return 0; cat "${{T}}/after" >> "${{T}}/held-connection.log"; "$@"; }}
"""
        names = ["held_through", "held_open", "section_control_restart"]
        return self.verdicts(CELL, names, stubs, "section_control_restart")

    def test_a_connection_cut_after_the_restart_does_not_pass(self):
        self.sound(self.held(r"125.0 heartbeat\n135.0 heartbeat\n"))
        self.broken(self.held(r"125.0 heartbeat\n126.0 closed EOFError\n"), "the held connection ended")
        self.broken(self.held(r"125.0 heartbeat\n135.0 heartbeat\n136.0 closed EOFError\n"), "the held connection ended")
        self.broken(self.held(""), "no guest frame arrived")

    # -- a node that says nothing

    SILENT = r"""
echo 'node=silent-node/7 error=refused "cannot open a placement channel"' > "${T}/api.log"
mkdir -p "${T}/secrets" "${T}/config" "${T}/work"
secrets="${T}/secrets" config_dir="${T}/config" work="${T}/work"
echo '[api]' > "${config_dir}/api-server.toml"
admitted=0
acc_secret() { echo secret > "$1"; }
api_log_count() { echo 0; }
# The replica calls the nodes that its file names once it has read it.
reload_replica() { admitted="$(grep -c '^node_id = "silent-node"$' "${config_dir}/api-server.toml")"; :; }
live_record() { echo '{"instance":{},"node_tag":"ab"}'; }
acc_uuid_v7() { echo 7; }
store_call() { echo 200; }
api() { echo 200; }
mc_http() { echo 200; }
new_sandbox() { echo sbx; }
boot_body() { echo '{}'; }
kill_sandbox() { :; }
sleep() { now_ms=$(( ${now_ms:-0} + 10000 )); }
api_metric() {
  case "$2" in
    agentrun_placement_dials_failed_total)
      (( admitted )) && echo dial >> "${T}/dials"
      cat "${T}/dials" 2>/dev/null | wc -l | tr -d ' ' ;;
    agentrun_placement_live_nodes_lowest) echo 1 ;;
  esac
}
"""

    def silent(self, broken=""):
        return self.verdicts(
            CELL, ["api_log_names", "section_silent_node"], self.SILENT + broken, "section_silent_node"
        )

    def test_a_log_check_reads_to_the_end_of_a_long_log(self):
        """A match in the first line, and a writer that has much more to write."""
        body = """
        set -o pipefail
        long() { echo "the line"; seq 1 200000; }
        missed=0
        for (( i = 0; i < 20; i++ )); do long | acc_input_has "the line" || missed=$(( missed + 1 )); done
        acc_expect "found each time" 0 "${missed}"
        if long | acc_input_has "another line"; then acc_fail "found what is not there"; fi
        """
        self.assertEqual(self.verdicts(CELL, [], "", body), ["PASS found each time (0)"])

    def test_a_silent_node_nobody_noticed_does_not_pass(self):
        self.sound(self.silent())
        still = "api_metric() { [[ $2 == *lowest ]] && echo 1 || echo 4; }"
        self.broken(self.silent(still), "the API server tried the silent node")
        self.broken(self.silent("reload_replica() { :; }"), "the API server tried the silent node")
        live = "api_metric() { echo dial >> \"${T}/dials\"; [[ $2 == *lowest ]] && echo 2 || wc -l < \"${T}/dials\"; }"
        self.broken(self.silent(live), "the silent node does not count as live")
        self.broken(self.silent(': > "${T}/api.log"'), "and its log names the node")
        slow = 'acc_now_ms() { local n; n=$(( $(cat "${T}/ms" 2>/dev/null || echo 0) + 9000 )); echo "${n}" | tee "${T}/ms"; }'
        self.broken(self.silent(slow), "but it took 9000 ms")

    # -- the reads a startup build records

    def first_reads(self, log):
        self.write("node.log", log)
        stubs = 'mc_logs_have() { grep -qF -- "$1" "${T}/node.log"; }'
        return self.verdicts(CELL, ["recorded_orders", "section_first_reads"], stubs, "section_first_reads")

    def test_an_absent_line_is_no_recorded_order(self):
        recorded = 'INFO a startup checkpoint\'s first reads are recorded artifact=a runs=3 pages={} took_ms=4\n'
        self.sound(self.first_reads(recorded.format(812)))
        self.assertTrue(self.first_reads("nothing\n")[0].startswith("SKIP "))
        self.assertTrue(self.first_reads(recorded.format(0))[0].startswith("SKIP "))
        lost = "WARN a startup build's recording failed: its checkpoint has no recorded order\n"
        self.broken(self.first_reads(recorded.format(812) + lost), "a node logged a startup build")

    # -- an upgrade that resumes a paused sandbox

    LIFE = r"""
echo running > "${T}/state"
echo 0 > "${T}/wakes"
state_of() { cat "${T}/state"; }
wait_state() { [[ "$(state_of)" == "$2" ]]; }
pause() { echo paused > "${T}/state"; echo 200; }
resume() { echo running > "${T}/state"; echo 200; }
upgraded() {
  if [[ "$(state_of)" == paused ]]; then
    echo running > "${T}/state"; echo $(( $(cat "${T}/wakes") + 1 )) > "${T}/wakes"
  fi
}
mc_http() { :; }
metric_value() { cat "${T}/wakes"; }
"""

    def lifecycle(self, broken=""):
        return self.verdicts(CELL, ["net_wakes", "section_lifecycle"], self.LIFE + broken, "section_lifecycle")

    def test_an_upgrade_to_a_sandbox_that_never_paused_does_not_pass(self):
        self.sound(self.lifecycle())
        # The first pause works and the second one is refused: the sandbox runs all along.
        refused = 'pause() { if [[ -e "${T}/once" ]]; then echo 409; else : > "${T}/once"; echo paused > "${T}/state"; echo 200; fi; }'
        lines = self.lifecycle(refused)
        self.broken(lines, "the pause before the upgrade answers")
        self.broken(lines, "the sandbox is running before the upgrade")
        self.broken(self.lifecycle('metric_value() { echo 0; }'), "the node counted one resume by an upgrade")

    # -- an archive after its predecessor was collected

    AGAIN = r"""
origin_id=origin
origin_dir="${T}/origin"
mkdir -p "${origin_dir}/roots"
: > "${origin_dir}/roots/second"
empty_body='{}'
archived_as=second
pause() { echo 202; }
resume() { echo 200; }
anchor() { printf '{"state":"archived","artifact_id":"%s"}' "${archived_as}" > "${last}"; }
artifact_record() { printf '{"durable_locations":["origin://origin/roots/second"]}' > "${last}"; }
artifact_state() { cat "${T}/artifact" 2>/dev/null || echo ready; }
collect_round() { :; }
condemned='{"candidates":[{"key":"blobs/sha256:orphan","copies":["c"]}],"doomed":["blobs/sha256:orphan"],"artifacts":[]}'
latest_condemnation() { echo "${condemned}"; }
wait_state() { :; }
state_of() { echo running; }
"""

    def again(self, broken=""):
        return self.verdicts(CELL, ["takes", "collection_again"], self.AGAIN + broken, "collection_again first")

    def test_a_second_archive_beside_the_first_ones_objects(self):
        self.sound(self.again())
        self.broken(self.again("archived_as=first"), "the second archive names first")
        self.broken(self.again('rm "${origin_dir}/roots/second"'), "its root is on the origin")
        self.broken(self.again('collect_round() { echo purged > "${T}/artifact"; }'), "a round leaves the second archive alone")
        self.broken(self.again("wait_state() { false; }"), "after the second archive's resume")
        named = "condemned='{\"candidates\":[{\"key\":\"roots/second\",\"copies\":[\"c\"]}]}'"
        self.broken(self.again(named), "a round does not name the second archive's root")

    # -- what a collector's rounds took

    def test_the_list_of_a_condemnation_is_read_by_its_number(self):
        # The list route answers a condemnation without what it took. The latest may be one that
        # observes, which is decided and not purged until the round after it.
        stubs = r"""
origin_id=origin
store_call() {
  case "$3" in
    */condemnations) echo '{"condemnations":[{"condemnation_id":2,"state":"purged","candidates":[]},{"condemnation_id":3,"state":"decided","candidates":[]}]}' ;;
    */condemnations/3) echo '{"condemnation_id":3,"candidates":[{"key":"blobs/a","copies":["c"]}]}' ;;
    *) echo '{}' ;;
  esac > "${last}"
}
"""
        body = 'c="$(latest_condemnation)"; echo "PASS $(takes "${c}" blobs/a) $(takes "${c}" blobs/b)"'
        lines = self.verdicts(CELL, ["condemnations", "latest_condemnation", "takes"], stubs, body)
        self.assertEqual(lines, ["PASS true false"])

    def test_a_boot_snapshot_is_read_after_its_first_line(self):
        self.write("boot.json", '{"format":2,"body_sha256":"x"}\n{"tenants":[{"name":"one"}]}')
        body = """for t in one two; do boot_snapshot_names "${T}/boot.json" "$t" && echo "PASS $t"; done"""
        self.assertEqual(self.verdicts(CELL, ["boot_snapshot_names"], "", body), ["PASS one"])

    # -- a node that serves before it holds its templates

    def test_a_node_is_waited_for_until_it_holds_its_templates(self):
        start, held = "logging initialized", "the node file's templates are registered held={} configured=2"
        body = 'if acc_wait_templates "${T}/node.log" 0 2> "${T}/why"; then echo "PASS held"; else echo "FAIL $(cat "${T}/why")"; fi'
        for lines, verdict in [
            ([start, held.format(2)], "PASS held"),
            ([start, held.format(2), start], "FAIL the node registered no template of its file"),
            ([start, "a configured template does not register: no root", held.format(1)], "FAIL the node holds 1 of the 2"),
            ([start, held.format(1), start, held.format(2)], "PASS held"),
        ]:
            self.write("node.log", "\n".join(lines) + "\n")
            came = self.verdicts("acceptance-lib.sh", ["acc_wait_templates"], "", body)
            self.assertTrue(came[0].startswith(verdict), came)

    # -- what a guest wrote to a live mount

    def slot(self, answer):
        stubs = f"""
out="${{last}}"
status=201
merge() {{ :; }}
slot_mount() {{ :; }}
create() {{ sid=reader; }}
end_sandbox() {{ :; }}
guest() {{ printf '{answer}'; }}
"""
        return self.verdicts(WARM, ["slot_writes_kept"], stubs, "slot_writes_kept source live")

    def test_a_write_that_stayed_in_its_guest_does_not_pass(self):
        self.sound(self.slot(r"by-alice by-bob 0\n"))
        self.broken(self.slot(r"0\n"), "another sandbox reads each user")
        self.broken(self.slot(r"by-alice by-bob 1\n"), "another sandbox reads each user")

    # -- a burst's refusals

    def burst(self, report):
        self.write("report.json", report if isinstance(report, str) else json.dumps(report))
        body = 'burst_counts "${T}/report.json" alone "${T}/counts"'
        return self.verdicts(BURST, ["burst_counts"], "samples=64", body)

    def test_a_refused_create_of_a_burst_does_not_pass(self):
        def counts(answered, refused, failed):
            return {"answered": answered, "refused": refused, "failed": failed}

        self.sound(self.burst({"creates": counts(80, 0, 0), "beside": None}))
        self.broken(self.burst({"creates": counts(80, 1, 0)}), "was refused: expected 0, got 1")
        self.broken(self.burst({"creates": counts(80, 0, 0), "beside": counts(9, 2, 0)}), "expected 0, got 2")
        self.broken(self.burst({"creates": counts(80, 0, 3)}), "failed: expected 0, got 3")
        self.broken(self.burst({"creates": counts(12, 0, 0)}), "only 12 creates")
        self.broken(self.burst({"notes": ["nothing said"]}), "left no report that counts its creates")

    # -- what the delta rounds of a replica carried

    # The guest is a directory here and its writer a process; each committed round copies the
    # directory, as `carry` does it. The guest comes back from the last copy.
    ROUNDS = r"""
id=sbx
dir="${T}"
writer_at="--dir /root/replica-writer"
samples="${T}/samples"
: > "${samples}"
mkdir -p "${T}/live/root" "${T}/live/shm" "${T}/back"
machine="${T}/live"
base64() { if [[ "$1" == -w0 ]]; then python3 -c 'import base64,sys; print(base64.b64encode(sys.stdin.buffer.read()).decode(), end="")'; else command base64 "$@"; fi; }
export -f base64
guest() {
  # Both paths are taken out before either is put in: ${machine} may lie under /dev/shm or /root.
  local c="${2//\/root\//@root@}"
  c="${c//\/dev\/shm\//@shm@}"
  c="${c//@root@/${machine}/root/}"
  c="${c//@shm@/${machine}/shm/}"
  bash -c "${c}" 2>> "${T}/guest.log" | sed 's/"cold": false/"cold": true/'
  return "${PIPESTATUS[0]}"
}
sleep() { command sleep 0.05; }
acc_now_ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
carry() { rm -rf "${T}/back/root" "${T}/back/shm"; cp -R "${T}/live/root" "${T}/live/shm" "${T}/back/"; }
echo 0 > "${T}/round"
round_of() {
  local r; r=$(( $(cat "${T}/round") + 1 )); echo "${r}" > "${T}/round"
  if (( r % 3 == 0 )); then
    kill -STOP "$(cat "${T}/live/shm/replica-writer.pid")"; carry "$(( r / 3 ))"
    kill -CONT "$(cat "${T}/live/shm/replica-writer.pid")"
  fi
  echo $(( r / 3 + 1 ))
}
"""
    ROUNDS_BODY = r"""
start_writer "${id}"
mc_until 1 true
for _ in $(seq 200); do sample "${id}" first && break; command sleep 0.05; done
[[ -n "${sampled}" ]] || { acc_fail "the writer wrote no block"; exit 0; }
first_copy="${sampled}"
kill -STOP "$(cat "${T}/live/shm/replica-writer.pid")"; cp -R "${T}/live/root" "${T}/live/shm" "${T}/back/"
kill -CONT "$(cat "${T}/live/shm/replica-writer.pid")"
sample "${id}" first; first_copy="${sampled}"
command sleep 0.3
watch_rounds "${id}" 4 60 || acc_fail "the rounds were not seen"
[[ "${last_round}" == 5 ]] || acc_fail "the last round reads ${last_round}"
command sleep 0.3
sample "${id}" seen
machine="${T}/back"
judge_writer "${id}" "${first_copy}" "${floor}"
"""

    def rounds(self, broken=""):
        names = ["start_writer", "signal_writer", "sample", "watch_rounds", "judge_writer"]
        return self.verdicts(REPLICA, names, self.ROUNDS + broken, self.ROUNDS_BODY)

    def test_a_replica_whose_delta_rounds_carry_nothing_does_not_pass(self):
        self.sound(self.rounds())
        # Every round is committed, and the replica stays the first full copy.
        self.broken(self.rounds("carry() { :; }"), "no delta round was exercised")
        # The first delta is carried and those after it are not.
        self.broken(
            self.rounds('eval "whole_$(declare -f carry)"; carry() { (( $1 > 1 )) || whole_carry; }'),
            "the guest lost more than its last round",
        )
        # The disk's delta is carried and the memory's is not.
        disk_only = 'carry() { rm -rf "${T}/back/root"; cp -R "${T}/live/root" "${T}/back/"; }'
        self.broken(self.rounds(disk_only), "blocks in its memory are wrong")

    # -- the processes of a lost host

    LOST = r"""
dir="${T}"
mkdir -p "${T}/node/vms/vm-1" "${T}/node/memory-backings/sbx-1" "${T}/node/root-backings/sbx-1" "${T}/node/root-backings/sbx-0"
start_ticks() { kill -0 "$1" 2>/dev/null && [[ "$(ps -o stat= -p "$1")" != Z* ]] && echo 77; }
for name in vmm pager block other; do
  /bin/sleep 60 > /dev/null 2>&1 & echo $! > "${T}/${name}"
  disown
done
printf '{"pid":%s,"process_start_ticks":77}' "$(cat "${T}/vmm")" > "${T}/node/vms/vm-1/owner.json"
printf '{"pid":%s,"start_time":77}' "$(cat "${T}/pager")" > "${T}/node/memory-backings/sbx-1/pager.owner.json"
printf '{"pid":%s,"start_time":77}' "$(cat "${T}/block")" > "${T}/node/root-backings/sbx-1/owner.json"
printf '{"pid":%s,"start_time":76}' "$(cat "${T}/other")" > "${T}/node/root-backings/sbx-0/owner.json"
printf 'torn' > "${T}/node/vms/vm-1/torn.json"
"""

    def lost(self, broken="", body=""):
        try:
            return self.verdicts(REPLICA, ["recorded", "end_recorded"], self.LOST + broken, 'end_recorded "${T}/node"\n' + body)
        finally:
            for name in ("vmm", "pager", "block", "other"):
                with open(os.path.join(self.dir.name, name)) as handle:
                    subprocess.run(["kill", "-KILL", handle.read().strip()], capture_output=True, check=False)

    def test_a_lost_host_leaves_no_process_and_no_other_process_is_ended(self):
        gone = 'for name in vmm pager block; do check "the ${name} is gone" eval "! start_ticks $(cat "${T}/${name}")"; done\n'
        spared = 'check "a pid that another process has by now is left alone" start_ticks "$(cat "${T}/other")" > /dev/null\n'
        self.sound(self.lost(body=gone + spared + 'check "three were ended" test "$(wc -l < "${T}/ended" | tr -d " ")" = 3'))
        survives = 'sleep() { :; }\nkill() { [[ "$1" == -KILL && "$2" == "$(cat "${T}/pager")" ]] || builtin kill "$@"; }'
        self.broken(self.lost(survives), "processes of the lost node run on")

    # -- the devices that a killed remote process leaves

    def devices(self, stubs, body):
        for name in ("device-stock", "run/started-disks", "run/shared/memory/a", "run/shared/images/b", "run/shared/disks/c", "dev"):
            os.makedirs(os.path.join(self.dir.name, "sys", name), exist_ok=True)
        self.write("sys/device-stock/3", "mark\n")
        self.write("sys/run/shared/memory/a/device.json", json.dumps({"device_id": 4, "mark": 9}))
        self.write("sys/run/shared/images/b/device.json", json.dumps({"device_id": 5, "mark": 9}))
        self.write("sys/run/shared/disks/c/device.json", json.dumps({"device_id": 7, "mark": 9}))
        self.write("sys/run/started-disks/6", json.dumps({"mark": 9, "state": "waiting"}))
        # The device 7 went, and its record is a leftover that names none of this host.
        for number in (3, 4, 5, 6):
            self.write(f"sys/dev/ublkc{number}", "")
        base = """
ACC_DEV_DIR="${T}/sys/dev"
rm -rf "${T}/run" "${T}/started"
mkdir -p "${T}/run"
cp -R "${T}/sys/run/." "${T}/run/"
printf '%s\\n' node log agentrund node.toml 0 > "${T}/run/.acc-remote-start"
alive=0
acc_alive() { (( alive )); }
acc_start_remote() { alive=1; printf '%s\\n' "$*" > "${T}/started"; }
acc_wait_remote() { return 0; }
acc_toml_get() { echo "${T}/sys"; }
acc_remote_ask() { rm -f "${T}"/sys/dev/*; }
# A socket's file outlives its process.
python3 -c 'import os, socket, sys; os.chdir(sys.argv[1]); socket.socket(socket.AF_UNIX).bind("remote.sock")' "${T}/run"
"""
        return self.verdicts("acceptance-lib.sh", ["acc_recorded_devices", "acc_close_backings"], base + stubs, body)

    def test_a_killed_remote_process_gives_its_devices_back_or_fails_its_drill(self):
        body = """
check "the backings are closed" acc_close_backings "${T}/run"
check "another process was started" grep -qx "node log agentrund node.toml 0" "${T}/started"
"""
        self.sound(self.devices("", body))
        self.broken(self.devices("acc_remote_ask() { :; }", body), "left devices: 3 device-stock/3; 4 shared/memory/a/device.json; 5 ")
        self.broken(self.devices("acc_remote_ask() { echo busy; return 1; }", body), "did not close its backings: busy")
        self.broken(self.devices("acc_wait_remote() { echo ended; return 1; }", body), "takes back the devices that node's left: ended")

    def test_a_process_that_runs_is_not_started_twice(self):
        body = """
check "the backings are closed" acc_close_backings "${T}/run"
check "no other process was started" test ! -e "${T}/started"
"""
        self.sound(self.devices("alive=1", body))

    def test_a_device_that_a_run_left_is_told_from_another_tenant_s(self):
        heading = "device\tmade_s\tholders\n"
        self.write("before.tsv", heading + "0\t100\t-\n1\t100\t42\n")
        after = "0\t100\t-\n1\t250\t-\n2\t150\t-\n3\t250\t42\n4\t260\t-\n"
        self.write("after.tsv", heading + after)
        body = 'acc_expect "left" "1 4 " "$(acc_ublk_left "${T}/before.tsv" 200 "${T}/after.tsv" 2> "${T}/others" | tr "\\n" " ")"\n'
        body += 'acc_expect "named" 2 "$(grep -c "not this run" "${T}/others")"\n'
        self.sound(self.verdicts("acceptance-lib.sh", ["acc_ublk_left"], "", body))

    def test_a_node_that_reached_a_memory_limit_fails_its_drill(self):
        calm = "low 0\nhigh 3\nmax 41\noom 0\noom_kill 0\noom_group_kill 0\n"
        body = 'ACC_REPORT_DIR="${T}"\n_acc_memory_kills "${T}" node-1\n'
        body += 'check "the counters are kept" cmp -s "${T}/memory.events" "${T}/memory-events-node-1.txt"'
        judged = lambda stubs="": self.verdicts("acceptance-lib.sh", ["_acc_memory_kills"], stubs, body)
        self.write("memory.events", calm)
        self.sound(judged())
        self.write("memory.events", calm.replace("oom 0", "oom 2").replace("oom_kill 0", "oom_kill 1"))
        self.broken(judged(), "node node-1 reached a memory limit of its cgroup tree: oom 2, oom_kill 1")
        self.sound(judged("ACC_MEMORY_KILLS_EXPECTED=1"))

    def test_a_drill_that_leaves_a_device_fails(self):
        heading = "device\\tmade_s\\tholders\\n"
        for left, judge in (("1\\t250\\t-\\n", self.broken), ("1\\t250\\t42\\n", None)):
            self.write("ublk-before.tsv", "device\tmade_s\tholders\n")
            stubs = f'acc_ublk_devices() {{ printf "{heading}{left}"; }}\nACC_REPORT_DIR="${{T}}"\nACC_UBLK_SINCE=200'
            lines = self.verdicts("acceptance-lib.sh", ["acc_ublk_left", "_acc_ublk_end"], stubs, "_acc_ublk_end")
            if judge:
                judge(lines, "that this run made and nobody holds: 1 ")
            else:
                self.assertEqual(lines, [])

    # -- the ladder of a dense host

    def density(self, *options):
        """The density script's own refusal of a request, before it touches the host."""
        given = {"--image": "i", "--mount": "/m", "--aio": "/kit", "--firecracker": "/fc", "--kernel": "/k",
                 "--tools": "/t", "--probe-v4": "a:1", "--probe-v6": "[::]:1", "--dns-resolver": "a:53"}
        words = [word for pair in given.items() for word in pair]
        return subprocess.run(["bash", os.path.join(SCRIPTS, DENSITY), *words, *options], capture_output=True,
                              text=True, check=False)

    def test_a_density_run_that_is_not_described_is_refused(self):
        os.mkdir(f"{self.dir.name}/report")
        self.write("report/ladder.tsv", "run\n")
        for options, why in (
            (["--steps", "10,many"], "--steps 10,many is no list of numbers"),
            (["--node-setting", "overcommit=16"], "--node-setting overcommit=16 is no TABLE.KEY=VALUE"),
            (["--cache", "warm"], "--cache warm"),
            (["--cloud-hypervisor", "/ch"], "a run measures one VMM"),
            (["--report-dir", f"{self.dir.name}/report"], "holds a run already"),
        ):
            done = self.density(*options)
            self.assertEqual(done.returncode, 2, done.stderr)
            self.assertIn(why, done.stderr)

    def test_a_line_of_the_ladder_says_what_the_run_was(self):
        report = {
            "burst": {"asked": 10, "created": 10, "usable": 9, "wrong_template": 0, "usable_us": {"p50": 7, "p99": 8}},
            "windows": [
                {"kind": "idle", "cost": {"host_mib": 40.04, "leaf_mib": 34, "available_percent": 61.26}},
                {"kind": "work", "cost": {"leaf_mib": 100}}, {"kind": "work", "cost": {"leaf_mib": 121}},
                {"kind": "quiet", "cost": {"leaf_mib": 90}},
            ],
            "climb": {"steady": "steady"},
        }
        self.write("r.json", json.dumps(report))
        body = 'for run in a b; do ladder_line "${run}" spread cold "${T}/r.json"; done'
        self.verdicts(DENSITY, ["ladder_line"], "alone=no", body)
        with open(f"{self.dir.name}/ladder.tsv") as text:
            heading, *lines = [line.rstrip("\n").split("\t") for line in text]
        self.assertEqual([line[0] for line in lines], ["a", "b"])
        line = dict(zip(heading, lines[0]))
        self.assertEqual((line["alone"], line["steady"], line["usable"], line["create_p50_us"]), ("no", "steady", "9", "-"))
        self.assertEqual((line["idle_available_percent"], line["work_leaf_mib"], line["usable_p99_us"]), ("61.3", "121", "8"))

    def test_a_stopped_process_goes_on_however_its_drill_ends(self):
        for drill, name, setup in (
            (REPLICA, "continue_stopped", "stopped_pid={pid}"),
            (FAULT, "resume_process", "pid={pid}; continued=0"),
        ):
            traps = re.findall(r"^trap .*(?:EXIT|INT|TERM|HUP).*$", source(drill), re.M)
            self.assertTrue(traps, drill)
            for ending in ("exit 1", "kill -TERM $$; :", "kill -HUP $$; :", ":"):
                for armed in (True, False):
                    process = subprocess.Popen(["/bin/sleep", "60"])
                    try:
                        script = "\n".join(
                            ["stopped_pid=''; continued=0", function(drill, name)]
                            + (traps if armed else [])
                            + [f"kill -STOP {process.pid}", setup.format(pid=process.pid), ending]
                        )
                        subprocess.run(["bash", "-c", script], capture_output=True, check=False)
                        state = subprocess.run(["ps", "-o", "stat=", "-p", str(process.pid)], capture_output=True, text=True, check=False).stdout
                        self.assertEqual(state.startswith("T"), not armed, (drill, ending, armed, state))
                    finally:
                        process.kill()
                        process.wait()

    def test_a_closed_terminal_ends_a_cell_drill_as_a_termination_does(self):
        # The exit trap runs on a hang-up too. What a trap does beside it, to end the drill that runs
        # below and to fail the run, is done only for the signals it names.
        for name in sorted(os.listdir(SCRIPTS)):
            if not re.match(r"(managed-cell|replica).*-acceptance\.sh$", name):
                continue
            for line in re.findall(r"^trap .*$", source(name), re.M):
                if " TERM" in line:
                    self.assertIn(" HUP", line, f"{name}: {line}")

    # The proxy in front of two store replicas.

    def test_two_store_replicas_both_carry_the_cell(self):
        program = re.search(r"<<'PY'\n(.*?)^PY$", function(CELL, "write_tcp_proxy"), re.M | re.S).group(1)
        proxy = os.path.join(self.dir.name, "tcp_proxy.py")
        with open(proxy, "w") as out:
            out.write(program)
        upstreams = []

        def answer(server, name):
            while True:
                try:
                    client, _ = server.accept()
                except OSError:
                    return
                client.sendall(name)
                client.close()

        for name in (b"a", b"b"):
            server = socket.create_server(("127.0.0.1", 0))
            threading.Thread(target=answer, args=(server, name), daemon=True).start()
            upstreams.append(server)
        with socket.create_server(("127.0.0.1", 0)) as free:
            port = free.getsockname()[1]
        process = subprocess.Popen([sys.executable, proxy, str(port), *(str(u.getsockname()[1]) for u in upstreams)])
        try:

            def ask():
                for _ in range(200):
                    try:
                        with socket.create_connection(("127.0.0.1", port), timeout=5) as client:
                            return client.recv(1)
                    except ConnectionRefusedError:
                        threading.Event().wait(0.05)
                raise AssertionError("the proxy does not listen")

            ask()
            answers = [ask() for _ in range(8)]
            self.assertEqual((answers.count(b"a"), answers.count(b"b")), (4, 4))
            # A replica that is gone is passed over, whoever's turn it is.
            if sys.platform == "linux":
                upstreams[0].shutdown(socket.SHUT_RDWR)  # Else the accept that waits keeps it open.
            upstreams[0].close()
            self.assertEqual({ask() for _ in range(4)}, {b"b"})
        finally:
            process.kill()
            process.wait()
            for server in upstreams:
                server.close()

    def served(self, idle=""):
        stubs = [
            'store_url=http://127.0.0.1:1; store_a_port=71; store_b_port=72',
            "mc_http() { printf '%s' \"$3\" > \"${T}/asked\"; }",
            f"metric_value() {{ [[ -n '{idle}' && \"$(cat \"${{T}}/asked\")\" == *:{idle or 0}/* ]] && echo 0 || echo 12; }}",
        ]
        return self.verdicts(CELL, ["store_replica_calls", "both_stores_served"], "\n".join(stubs), "both_stores_served")

    def test_a_store_replica_that_ran_no_call_does_not_pass(self):
        self.sound(self.served())
        self.broken(self.served("71"), "store-a ran no store call")
        self.broken(self.served("72"), "store-b ran no store call")

    # -- what the nodes say of a move

    LINES = ["node_lines", "line_field"]

    def climbed(self, generations, folds="0", rounds=False):
        """The guest of the deepest chain, whose stops log `generations`, one a move; over their
        `rounds` it is the remote process that logs them."""
        said, log = f"a handoff's memory is sealed artifact=art1 sealed_bytes=5 join_pages=0 runs=1 folds={folds}", "node.log"
        if rounds:
            said, log = "a stop is encoded over its rounds artifact=art1 chain=sha256:aa", "remote.log"
        stubs = f"""
moves=0
levels=({generations})
tenant_id=t
boot_body() {{ echo '{{}}'; }}
new_sandbox() {{ echo sbx; }}
kill_sandbox() {{ :; }}
next_node() {{ echo 0; }}
guest() {{ echo same; }}
move() {{
  local n; n="$(cat "${{T}}/moves")"; n="${{n:-0}}"; echo "$(( n + 1 ))" > "${{T}}/moves"
  [[ -n "${{levels[n]:-}}" ]] && echo "INFO x: {said} generations=${{levels[n]}}" >> "${{T}}/{log}"
  echo "completed running_on_target"
}}
"""
        stubs += 'remote_log() { echo "${T}/remote.log"; }\n'
        for name in ("moves", "node.log", "remote.log"):
            self.write(name, "")
        return self.verdicts(CELL, self.LINES + ["stops_of", "section_deepest_chain"], stubs, "section_deepest_chain")

    def test_a_chain_that_no_move_finds_folded_does_not_pass(self):
        self.sound(self.climbed("0 3 4 5 6 7 8 2"))
        self.sound(self.climbed("0 3 4 5 6 7 8 2", rounds=True))
        self.sound(self.climbed("0 3 4 5 6", folds="1"))
        self.broken(self.climbed(" ".join(str(n) for n in range(1, 71))), "no move found")
        self.broken(self.climbed(""), "logged no stop of it")
        # A stop that said nothing is not judged by the line of the stop before it.
        self.broken(self.climbed("0 3 4"), "logged no stop of it")

    def hot(self, ready, rose):
        self.write("node.log", ready)
        stubs = f"""
tenant_id=t
new_sandbox() {{ echo sbx; }}
kill_sandbox() {{ :; }}
guest() {{ :; }}
remote_metric() {{ local n; n="$(cat "${{T}}/founds" 2>/dev/null || echo 4)"; echo "$(( n + {rose} ))" > "${{T}}/founds"; echo "${{n}}"; }}
"""
        names = self.LINES + ["pushed_ready", "pushed_at_hot"]
        return self.verdicts(CELL, names, stubs, "pushed_at_hot art1-a")

    def test_a_second_guest_at_hot_that_founds_a_device_does_not_pass(self):
        ready = "INFO x: a pushed startup checkpoint is ready artifact=art1-a level=Hot memory=sha256:aa\n"
        self.sound(self.hot(ready, 0))
        self.broken(self.hot(ready, 1), "founds no device")
        self.broken(self.hot(ready.replace("Hot", "Head"), 0), "laid out the template at hot")

    def head(self, filled):
        self.write(
            "node.log",
            "INFO x: a pushed startup checkpoint is ready artifact=art1-h level=Head memory=sha256:bb\n"
            f"INFO x: a hydration fill ended key=memory-sha256:bb objects=1 filled={filled} held=0\n",
        )
        stubs = """
tenant_id=t
default_vcpus=1
default_mem_mib=512
sleep() { :; }
register_pushed() { :; }
api() { if [[ "$2" == *:startup || "$2" == */startup ]]; then echo 202; else echo 200; fi; }
operation_wait() { echo succeeded; }
echo '{"operation_id":"1","startups":[{"artifact_id":"art1-h"}]}' > "${last}"
"""
        names = self.LINES + ["pushed_ready", "pushed_startup", "section_pushed_at_head"]
        return self.verdicts(CELL, names, stubs, "section_pushed_at_head")

    def test_a_template_at_head_whose_data_is_filled_does_not_pass(self):
        self.sound(self.head(0))
        self.broken(self.head(1), "no node filled the data")

    # -- a phase timed between two scrapes

    def test_a_phase_is_counted_between_two_scrapes_alone(self):
        series = 'agentrun_phase_duration_seconds_%s{phase="live_mount_guest"} %s\n'
        self.write("a-0.prom", series % ("count", 5) + series % ("sum", "1.0"))
        self.write("b-0.prom", series % ("count", 7) + series % ("sum", "1.5"))
        body = """
acc_expect "two of 250 ms" "2 250.0" "$(phase_between a b live_mount_guest)"
acc_expect "none of another" "0 0.0" "$(phase_between a b live_mount_acquire)"
"""
        self.sound(self.verdicts(WARM, ["phase_between"], 'dir="${T}"', body))

    # -- what a publication made

    def published(self, producer, kept=("sha256:a",), disk="sha256:d"):
        record = json.dumps({"startups": [{"artifact_id": "art1-s", "producer": producer}]})
        versions = self.versions(
            {"drill-base": (["sha256:a"], "sha256:d"), "drill-held": (kept, disk)}
        )
        stubs = f"""
ops_dir="${{T}}"
pub_op=op
store_url=http://store
tenant_id=t
echo '{{"result":{{"template":{{"startup_artifact_id":"art1-s"}}}}}}' > "${{T}}/op.json"
{versions}
http() {{ case "$3" in http://store/*) echo '{record}' > "$1" ;; *) version "$1" "$3" ;; esac; }}
"""
        helpers = ["operation_names", "images_of", "captured"]
        return self.verdicts(TEMPLATE, helpers, stubs, "captured drill-held drill-held drill-base")

    @staticmethod
    def versions(of):
        """`version <out> <url>` writes the public record of the version that the URL names."""
        records = {
            name: {"layers": [{"digest": layer} for layer in layers], "disk_digest": disk}
            for name, (layers, disk) in of.items()
        }
        cases = "".join(f"*/{name}) echo '{json.dumps(body)}' > \"$1\" ;; " for name, body in records.items())
        return f"""
report_dir="${{T}}"
api_url=http://api
tenant_id=t
tenant_token=token
version() {{ case "$2" in {cases} *) echo '{{}}' > "$1" ;; esac; }}
"""

    def test_a_checkpoint_built_by_a_start_is_no_capture(self):
        self.sound(self.published("source"))
        self.broken(self.published("start"), "made from its source")

    def test_a_capture_stands_on_the_images_of_its_source(self):
        self.broken(self.published("source", kept=("sha256:a", "sha256:b")), "keeps its source's layers")
        self.broken(self.published("source", disk="sha256:e"), "its disk stands on its source's")

    def test_a_published_version_adds_one_layer(self):
        def added(layers, source=("sha256:a",)):
            versions = self.versions({"base": (source, "sha256:d"), "next": (layers, "sha256:e")})
            stubs = versions + 'http() { version "$1" "$3"; }\n'
            return self.verdicts(TEMPLATE, ["images_of", "one_layer_more"], stubs, "one_layer_more next base")

        self.sound(added(["sha256:a", "sha256:b"]))
        self.sound(added(["sha256:a", "sha256:b", "sha256:c"], source=("sha256:a", "sha256:b")))
        for layers in (["sha256:a"], ["sha256:b"], ["sha256:a", "sha256:b", "sha256:c"], []):
            self.broken(added(layers), "adds one")
        # Two records that name no layers are not two versions of the same ones.
        self.broken(added([], source=()), "adds one")

    # The suites that a runner may leave out.

    def test_a_body_that_a_drill_writes_itself_names_every_required_field(self):
        for script in ("paged-checkpoint-acceptance.sh", "hydration-acceptance.sh"):
            restore = re.search(r"\{request_id: \$request.*?archive_target: [^}]*\}", source(script), re.S).group()
            for schema in ("NodeRestoreRequest", "SandboxRestoreSpec", "ReadyArtifactDescriptor"):
                self.assertEqual(unnamed(schema, restore), [], f"{script}: {schema}")
            self.assertEqual(unnamed("NodeMutationRequest", function(script, "mutation")), [])
            self.assertEqual(unnamed("NodePauseRequest", function(script, "pause_body")), [])
            self.assertEqual(unnamed("NodeRestoreRequest", restore.replace("virt:", "")), ["virt"])
        egress = source("native-egress-acceptance.sh")
        create = re.search(r"^create = \{.*?^\}$", egress, re.M | re.S).group()
        for schema in ("NodeCreateRequest", "NodeWorkload"):
            self.assertEqual(unnamed(schema, create), [], schema)

    def test_the_sandbox_of_the_renewals_outlives_the_load(self):
        section = function(CELL, "section_renewals")
        self.assertIn('\\"ttl_secs\\":$(( renewals + 1800 ))', section)
        self.assertNotIn("${first}", section)

    def test_the_load_of_the_renewals_knows_the_guest_s_answer(self):
        section = function(CELL, "section_renewals")
        call = eval(re.search(r'\{"name": "ingress".*\}', section).group(), {"url": "URL"})  # the drill's own line
        with tempfile.TemporaryDirectory() as folder:
            with socket.socket() as free:
                free.bind(("127.0.0.1", 0))
                port = free.getsockname()[1]
            serve = [sys.executable, os.path.join(SCRIPTS, "public-path.py"), "serve", "--port", str(port)]
            guest = subprocess.Popen(serve, stdout=subprocess.PIPE, text=True)
            try:
                self.assertIn("ready", guest.stdout.readline())
                stop = os.path.join(folder, "stop")
                calls = json.dumps([{**call, "url": f"http://127.0.0.1:{port}/"}])
                load = [sys.executable, os.path.join(SCRIPTS, "steady-load.py"), calls, stop]
                running = subprocess.Popen(load, stdout=subprocess.PIPE, text=True)
                threading.Timer(1.0, lambda: open(stop, "w").close()).start()
                result = json.loads(running.communicate(timeout=30)[0])["ingress"]
            finally:
                guest.kill()
                guest.communicate()
        self.assertEqual((result["failed"], result["faults"]), (0, []))
        self.assertGreater(result["served"], 0)

    def test_a_skip_that_no_line_lists_does_not_pass(self):
        suite = "agentrun-vmm-firecracker|--test binary|"
        listed = "test linux::a ... skipped: AGENTRUN_FIRECRACKER_BINARY is not set\n"
        new = "test linux::b ... skipped: /dev/kvm is not there\n"

        def unlisted(suite, log):
            script = function("privileged-tests.sh", "unlisted_skips") + '\nunlisted_skips "$1" "$2"'
            ran = subprocess.run(
                ["bash", "-c", script, "test", suite, os.path.join(SCRIPTS, "runner-skips.tsv")],
                input=log, capture_output=True, text=True, check=True,
            )
            return ran.stdout

        self.assertEqual(unlisted(suite, "running 2 tests\n" + listed), "")
        self.assertEqual(unlisted(suite, listed + new), new)
        self.assertEqual(unlisted("agentrun-net|--test kernel|", listed), listed, "another suite's line excused it")
        self.assertIn("scripts/runner-skips.tsv", source("privileged-tests.sh"))
        suites = re.search(r"^suites=\((.*?)^\)", source("privileged-tests.sh"), re.M | re.S).group(1)
        for line in source("runner-skips.tsv").splitlines():
            if not line.startswith("#"):
                self.assertIn(f'"{line.split(chr(9))[0]}"', suites)

    # -- a node's hub beside its book of slots

    HUB = """
held="at0abaaaaaaaaaa" ready="at0abbbbbbbbbbb" flows="tcp 6 zone=7 src=192.0.2.1 dst=192.0.2.2" neighbours=""
stock='"target":1,"ready":1,"building":0,"attaching":0,"pooled":0,"held":1,"released":0,"doomed":0,"strays":0'
waiting=0 links="${held} ${ready}"
state() {
  echo '{"hub":"arhub-0ab","stock":{'"${stock}"'},"sweep":{"waiting":'"${waiting}"',"apart":0},'
  echo '"slots":[{"sandbox":"one","tap":"'"${held}"'","zone":7}]}'
}
ip() {
  local link index=3
  [[ "$1 $2" == "-n arhub-0ab" ]] && shift 2
  case "$*" in
    "-o link show") echo "2: hup@if9: <UP> mtu 1500"
      for link in ${links}; do echo "$(( index++ )): ${link}: <BROADCAST> mtu 1500"; done ;;
    "neigh show nud permanent") printf '%s' "${neighbours}" ;;
    "netns exec arhub-0ab conntrack -L") printf '%s\\n' "${flows}" ;;
  esac
}
conntrack() { :; }
sleep() { now_ms=$(( now_ms + 30000 )); }
"""

    def hub(self, changed):
        names = ["acc_json", "_acc_hub_left", "acc_hub_settled"]
        return self.verdicts("acceptance-lib.sh", names, self.HUB, f"{changed}\nacc_hub_settled the-node state")

    def test_a_hub_holds_what_the_nodes_book_says_and_no_more(self):
        self.sound(self.hub(""))
        self.sound(self.hub('neighbours="198.18.0.2 dev hup lladdr 02:53:42:00:00:03 PERMANENT"'))
        for broken, step in [
            ('links="${links} at0abcccccccccc"', "3 TAPs for 2 slots"),
            ('links="${ready} at0abcccccccccc"', "no TAP at0abaaaaaaaaaa of one"),
            ('neighbours="198.18.0.6 dev ${held} lladdr 02:53:42:00:00:02 PERMANENT"', "the neighbour 198.18.0.6"),
            ('flows="${flows} zone=12"', "flows in the zones 12 of no run"),
            ("waiting=2", "2 that wait for the sweep"),
            ('stock="${stock/\\"strays\\":0/\\"strays\\":1}"', "1 strays"),
            ("state() { return 1; }", "did not say what its network holds"),
        ]:
            with self.subTest(broken):
                self.broken(self.hub(broken), step)

    def test_a_flow_of_an_admission_is_told_from_the_hosts_own(self):
        flow = "{} 6 431999 ESTABLISHED src=10.0.0.2 dst=192.0.2.1 sport=40000 dport=443 [ASSURED] {}use=1\n"
        listing = "".join([
            flow.format("tcp     ", "mark=0 "),
            flow.format("tcp     ", ""),
            flow.format("tcp     ", "mark=16384 zone=3 "),
            flow.format("tcp     ", "mark=2147483649 zone=12 "),
            flow.format("udp     ", "mark=4294967295 "),
        ])
        script = function("linux-suites.sh", "marked_flows") + "\nmarked_flows"
        ran = subprocess.run(["bash", "-c", script], input=listing, capture_output=True, text=True, check=True)
        self.assertEqual(
            ran.stdout.splitlines(), ["tcp zone=12 mark=2147483649", "udp zone=0 mark=4294967295"]
        )
        kinds = re.findall(r'> "\$\{dir\}/(\w+)"', function("linux-suites.sh", "snapshot"))
        compared = re.search(r"^for kind in (.*); do$", source("linux-suites.sh"), re.M).group(1).split()
        self.assertEqual(sorted(kinds), sorted(compared), "a list is made and not compared, or the other way round")

    def test_a_suite_without_a_test_is_one_of_the_list_and_no_other_is(self):
        suites = re.search(r"^named_suites=\((.*?)^\)", source("linux-suites.sh"), re.M | re.S).group(1)
        rows = [row.split("|") for row in re.findall(r'^    "(.*)"$', suites, re.M)]
        self.assertGreater(len(rows), 10)
        listed = [line.split("\t") for line in source("unported-steps.tsv").splitlines()]
        listed = {fields[1] for fields in listed if fields[0] == "linux-suites"}
        self.assertEqual({row[0] for row in rows if row[1] == "-"}, listed)

    # -- whether an Android guest is whole

    ANDROID = r"""
completed=1 services="SurfaceFlinger input activity" picture=48211 tapped=""
ticks="120 60" lost=0 refused=0
android() { # <sandbox> <command line>
  local s
  case "$2" in
    "getprop sys.boot_completed") echo "${completed}" ;;
    *"service check"*) for s in SurfaceFlinger input activity; do
        [[ " ${services} " == *" ${s} "* ]] && echo "Service ${s}: found" || echo "Service ${s}: not found"
      done ;;
    screencap*) echo "${picture}" ;;
    "input tap"*) [[ -z "${tapped}" ]] || echo "${tapped}"; echo "ended 0" ;;
    "logcat -d") echo "a line of Android's log" ;;
    cut*) echo "${ticks}" ;;
    logcat*) echo "${lost}" ;;
    dmesg*) echo "${refused}" ;;
  esac
}
"""

    def android(self, broken, ask='acc_android_whole android sbx "after a fork" "a: "'):
        names = ["acc_android_whole", "acc_android_booted_clean"]
        return self.verdicts("acceptance-lib.sh", names, self.ANDROID, f"{broken}\n{ask}")

    def test_an_android_guest_is_whole_only_with_its_services_its_picture_and_its_touch(self):
        self.sound(self.android(":"))
        self.assertFalse(os.path.exists(os.path.join(self.dir.name, "android-sbx.log")))
        self.broken(self.android("completed="), "reports its boot completed after a fork")
        # The tools end with 0 in each of these.
        self.broken(self.android('services="input activity"'), "answer after a fork: expected 3, got 2")
        self.broken(self.android('tapped="Error: Could not access the Input Manager"'), "a tap is taken")
        self.broken(self.android("picture=0"), "no picture after a fork: 0 bytes")
        with open(os.path.join(self.dir.name, "android-sbx.log")) as log:
            self.assertIn("a line of Android's log", log.read(), "its log is kept")

    def test_a_boot_that_compiled_shaders_or_lost_a_process_is_not_clean(self):
        ask = 'acc_android_booted_clean android sbx "a: "'
        self.sound(self.android(":", ask))
        self.broken(self.android('ticks="700 160"', ask), "the composer took 700 160 ticks")
        self.broken(self.android("ticks=", ask), "an unread number")
        self.broken(self.android("lost=1", ask), "OpenGL driver")
        self.broken(self.android("refused=2", ask), "refused no freeze")

    # -- what a drill's node keeps ready

    def stock(self, asked, tables=""):
        """The stocks of the example node file once a drill gave it its own, under ACC_POOL_STOCK=`asked`."""
        with open(os.path.join(SCRIPTS, "..", "deploy", "agentrund.example.toml")) as handle:
            self.write("node.toml", handle.read())
        names = ("acc_die", "_acc_toml", "acc_toml_set", "acc_toml_get", "acc_pool_stock")
        library = [re.search(r"^_ACC_TOML_PY='.*?^'$", source("acceptance-lib.sh"), re.M | re.S).group(0)]
        library += [function("acceptance-lib.sh", name) for name in names]
        asks = [] if asked is None else [f"ACC_POOL_STOCK={asked}"]
        reads = [
            f'acc_toml_get "$1" {table} {key}'
            for table, key in (
                ("pool.process", "low_watermark"),
                ("pool.process", "high_watermark"),
                ("pool.process", "ready_leaves"),
                ("pool.slot", "high_watermark"),
                ("pool.ublk", "high_watermark"),
            )
        ]
        script = "\n".join(["acc_note() { :; }", *library, *asks, tables, 'acc_pool_stock "$1"', *reads])
        ran = subprocess.run(
            ["bash", "-c", script, "test", os.path.join(self.dir.name, "node.toml")],
            capture_output=True, text=True, check=False,
        )
        return ran.returncode, ran.stdout.split()

    def test_a_drill_s_node_keeps_few_idle_vmms_unless_the_shipped_depths_are_asked_for(self):
        self.assertEqual(self.stock(None), (0, ["8", "8", "8", "8", "64"]))
        self.assertEqual(self.stock("16,128"), (0, ["16", "16", "16", "16", "128"]))
        none = 'acc_toml_set "$1" pool.process low_watermark 0\nacc_toml_set "$1" pool.process high_watermark 0'
        self.assertEqual(self.stock(None, none), (0, ["0", "0", "8", "8", "64"]), "the drill's own depth stays")
        status, shipped = self.stock("shipped")
        self.assertEqual(status, 0)
        self.assertGreater(int(shipped[0]), 1000)
        self.assertNotEqual(self.stock("many")[0], 0)


if __name__ == "__main__":
    unittest.main()

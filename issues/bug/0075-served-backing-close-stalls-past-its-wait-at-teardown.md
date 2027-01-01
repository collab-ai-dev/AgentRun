---
id: 75
title: "A served backing's close outlasts its 10 s wait when its VM ends: the remote process abandons its tasks, and the node's later closes are refused as already closing"
type: bug
labels: [type/bug, area/node, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: M8
resolution: "fixed in d3a50174"
---

## Summary

On the x86_64 KVM host, both backends' full acceptance runs pass (run 5: 73 passed each), but
the remote process logs `a backing's tasks did not end in 10 s; abandoned` 11 times in each run.
In the same runs the control process logs 12 to 13 `an unheld backing was not closed` and 2
`a backing was not closed` warnings, each `refused: <rootfs|memory> backing ... is already
opening or closing`. Run 4 (2026-12-07) logged 52 such lines on Cloud Hypervisor, so this
predates the fixes of issues 0053 to 0074.

## Environment

x86_64 KVM host (kernel 6.18, ublk with user copy and worker recovery), the kit of 2026-12-08
(Cloud Hypervisor v55.0.0 with its 35 patches, Firecracker v1.18.0-dev with its 34), acceptance with one worker.

## Steps to reproduce

1. Run the full acceptance on either backend (`acceptance --test-threads 1`).
2. Grep the run's `acceptance-logs/*-remote.log` for `did not end in 10 s` and
   `*-control.log` for `backing was not closed`.

## Expected behavior

A served backing whose VM has ended closes within its wait: its ublk device is stopped and
deleted, its tasks end, and its directory is removed. A keeper's close of an unheld backing
finds it closed or closes it.

## Actual behavior

```text
02:50:18.439 WARN agentrun_vmm_driver::vmm_log: the VMM's log backend_id="ch-...-3" why="a kill found the VMM exited"
02:50:18.458 WARN agentrun_daemon::keepers: an unheld backing was not closed ... error=the remote process refused a backing's close: refused: memory backing ar1-5rp5oasn-...-1 is already opening or closing
02:50:38.414 WARN agentrun_remote::backing::table: a backing's tasks did not end in 10 s; abandoned key=rootfs backing ar1-5rp5oasn-03hdlax5...-1
02:50:38.684 INFO agentrun_daemon::start: stop: end fetches, leave every device for the next process process="remote"
```

The scenarios that log it include `r1.guest.damon-reclaim`, `r2.discovery.peer`,
`r2.hydration.running`, `r2.redis-loss` and `r3.host-loss`: those whose VMs are killed or whose
nodes stop with served devices open.

## Logs and evidence

Run 5 logs under `/data/nvme1/ar/{ch,fc}/acceptance-logs` on the host (entries from
2026-12-08T02:45Z), scoreboards `results/{ch,fc}-run5.json`.

| Backend | Abandoned after 10 s | Unheld close refused (rootfs / memory) | Served close refused |
|---|---|---|---|
| Cloud Hypervisor | 11 | 10 / 3 | 2 |
| Firecracker | 11 | 10 / 2 | 2 |

## Analysis

`BackingTable::close_entry` (`crates/runtime/remote/src/backing/table.rs`) removes the entry,
ends its writer, then runs the served device's `close()` off the runtime under `CLOSE_WAIT`
(10 s). On a timeout it only warns and removes the backing's directory; the device and its
queue tasks are left to the next process's take-back. While that close runs, a second close
(the control process's keeper of unheld backings, or the served subsystem) is refused by
`try_busy` as `already opening or closing`, and the node only warns.

Not known yet: what the device close waits on. Candidates are a ublk `STOP_DEV` or `DEL_DEV`
that waits for an opener still holding the block device (a VMM in exit, or a stocked process),
and queue tasks blocked on a fetch that the stop does not cancel.

## Proposed next steps

1. Log the close's phases (stop, delete, tasks joined) with their durations, and run
   `r1.guest.damon-reclaim` alone to find the phase that waits.
2. Make the close end what it waits on (cancel the queue's fetches, or wait for the VMM's exit
   before the stop), so it ends within its wait.
3. Let a second close of a backing that is closing wait for the first and answer its outcome,
   rather than refuse.

## Acceptance criteria

- [x] A full acceptance run on each backend logs no `did not end in 10 s` and no refused close.
      (run 7: Firecracker 73 passed, Cloud Hypervisor 73 passed; 408 log files each, both counts 0)
- [x] A test closes a served backing whose VM was killed, and the close ends within its wait.
      (`agentrun-ublk --test device` `a_device_whose_consumer_is_gone_is_taken_down_at_once_and_an_open_one_waits`:
      34 ms on the x86_64 host; the remote's `table.test.rs` and `liveness.test.rs`)

## Fix (2026-12-08)

### Measured cause

The close's phases were logged with their durations (`r2.discovery.peer`, `r2.hydration.running`,
`r2.redis-loss`, `r3.host-loss` on Cloud Hypervisor), and a sampler read the kernel stacks of the
remote process's threads and the openers of every `/dev/ublkb*` each 0.25 s. `r1.guest.damon-reclaim`
alone opens no served backing, so it does not reproduce it.

- A memory device's teardown takes 24 to 42 ms and the liveness writer's end 518 to 550 ms (the
  writer waited out its 1 s interval after its last write; an end did not wake it).
- Every root device whose close outlasts its wait waits in `DEL_DEV`. The served run asked the
  close at 07:07:58.032; the remote process abandoned it at 07:08:08.033 (`did not end in 10 s`),
  and the device's teardown ended at 07:08:08.037 (`took_ms=10004`), 4 ms after the control
  process's close returned and dropped the run, which logged `a VMM exited; its run ends` at
  07:08:08.038. In the sample at 07:06:09.256 the remote's io-wq worker sat in
  `ublk_ctrl_del_dev+0x119` <- `ublk_ctrl_uring_cmd` <- `io_uring_cmd` while the control process
  held `/dev/ublkb0 (deleted)` (fd 164).

`DEL_DEV` waits for every open of the block device. The control process's root hold
(`RemoteHold`, `crates/runtime/node/src/subsystems/backings.rs`) keeps its own descriptor of the
device, and `ServedRuns::close_run` asked the remote close while the run, and so that descriptor,
was still held: the close waited for the caller. When the death handler's close ran that way, the
remote waited its full 10 s and abandoned the device, whose delete finished as soon as the close
answered and the run dropped. Meanwhile the control process's keeper, which closes unheld backings
every second, and the served subsystem asked the same key while the other's close ran, and the
later one was refused `already opening or closing` by `try_busy`.

### Change

- `crates/runtime/node/src/subsystems/served.rs`: `close_run` drops the run's holds (the root
  device's descriptor among them) before it asks the memory and root closes. A unit test checks
  that every hold is gone when each close is asked.
- `crates/runtime/node/src/subsystems/backings.rs`: a root open whose device cannot be identified
  drops its open before it closes the backing it just opened (the same wait, on a rare path).
- `crates/runtime/remote/src/backing/table.rs`: a close of a backing that is opening or closing
  waits for that lock (at most 20 s, `BUSY_WAIT`; refused, retryable, past it), then closes what
  is left, usually nothing, and answers `Closed`; an open in that case is still refused, retryable.
  Each close logs its writer's and device's time at debug (`a backing is closed`). Test:
  `a_close_of_a_closing_backing_waits_for_it_and_an_open_is_refused` (a fake device whose close is
  held shut).
- `crates/runtime/remote/src/backing/liveness.rs`: `end()` cuts the writer's interval short, so a
  close no longer waits up to 1 s for it. Test: `an_end_cuts_the_writer_s_wait_short`.
- `crates/runtime/ublk/src/lifecycle.rs`, `served.rs`: `teardown`, `take_down` and `take_down_now`
  take a clock and answer a `TeardownReport` (the stop's turn, `STOP_DEV`, the queues' joins,
  `DEL_DEV`); `crates/runtime/remote/src/driver/ublk.rs` logs it at debug (`a device is taken
  down`). Test: `a_teardown_answers_each_step_s_time`.
- `crates/runtime/ublk/tests/device.rs` (privileged, in `scripts/privileged-tests.sh`'s
  `agentrun-ublk --test device`; prints `skipped:` without the driver or root):
  `a_device_whose_consumer_is_gone_is_taken_down_at_once_and_an_open_one_waits`. A process reads
  through a served device and is killed; the device's teardown then ends within the close's wait.
  On the host: 34 ms (`stop` 29 ms, `delete` 5 ms). A second device whose block device the test
  still holds waits in `DEL_DEV` until the open closes (`delete` 480 ms after a 500 ms hold).

Design pages changed: `docs/contracts/node-channels.md` (Close: a close of a closing backing waits
and answers `Closed`; the control process closes its own descriptor first), `docs/node/remote-process.md`
(the order of a run's closes, the debug logs, the liveness writer's end), `docs/node/ublk-devices.md`
("Every open goes before a close").

This matches sandbox-lab: its close waits for the key's lock (`hold_key().await`) while an open
only tries it (`try_hold_key`), its close is bounded by a 10 s grace, and its control process asks
a root backing's close only once the VM in front of it is gone, because deleting waits for every
open of the block device.

### Results

Local (macOS): `cargo test -p agentrun-ublk -p agentrun-remote` passes (remote lib 173, ublk lib 83, the
integration suites); clippy `--all-targets -D warnings` is clean on both crates.

x86_64 KVM host, privileged `agentrun-ublk --test device`: 3 passed, none skipped. A device whose consumer was
killed came down in 34 ms (stop 29 ms, delete 5 ms). One whose block device was still open waited 480 ms in
`DEL_DEV`, until that open was closed.

Acceptance with the fix: each run below was under the shared lock, one worker, with the remote at `debug`. The
scenarios were the 12 `r1.lifecycle.` ones plus `r1.guest.damon-reclaim`, `r2.discovery.peer`,
`r2.hydration.running`, `r2.redis-loss` and `r3.host-loss`.

| Backend | Result | Logs | `did not end in 10 s` | refused or failed closes | close `took_ms` (min / median / max) | teardown `stop_ms` / `delete_ms` (median) |
|---|---|---|---|---|---|---|
| Cloud Hypervisor | 17 passed | 63 | 0 | 0 | 36 / 40 / 52 | 34 / 5 |
| Firecracker | 17 passed | 63 | 0 | 0 | 33 / 34 / 42 | 30 / 3 |

Run 5 had 11 abandoned closes per backend; this run has none. A first Firecracker attempt failed at every node's
start, with "descriptor 3 of the spawn block is taken". The runner script had used `flock` without `-o`, so the
lock's descriptor reached `agentrund`. It ran again with `flock -o`.

Full acceptance (run 7, the kit rebuilt from the working tree, one worker): Firecracker 73 passed, 0 failed, 51
ignored; Cloud Hypervisor 73 passed, 0 failed, 51 ignored (the rerun with issue 0077's fix). In the 408 log files of
each run, `did not end in 10 s`, `already opening or closing`, `still opening or closing after`, `backing was not
closed` and `a backing's close failed` each count 0.

## References

- `crates/runtime/remote/src/backing/table.rs` (`close`, `close_entry`, `CLOSE_WAIT`)
- `crates/runtime/daemon/src/keepers.rs` (`an unheld backing was not closed`)
- Issue 0062 (the served-device startup scenarios, which now pass)

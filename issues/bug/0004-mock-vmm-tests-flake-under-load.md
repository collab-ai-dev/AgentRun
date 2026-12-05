---
id: 4
title: "Mock-VMM tests flake under heavy machine load: the mock VMM did not listen"
type: bug
labels: [type/bug, area/vmm, area/harness, priority/p3]
status: closed
opened: 2026-12-04
milestone: none
closed: 2026-12-05
resolution: fixed in the commit after 3530fe3 (the Firecracker proof mocks are written once and run before any proof)
---

## Summary

Two tests that start a mock VMM fail intermittently when the machine is heavily loaded (several
`cargo test` runs in parallel), with the mock VMM reported as not listening on its API socket. Both
pass when run alone or serially:

- `crates/vmm/firecracker/tests/proofs.rs` (the start-up proofs against a mock `firecracker` script).
- `crates/vmm/cloud-hypervisor/tests/driver.rs`, `a_fixed_vm_refuses_a_resize_before_anything_moves`.

## Environment

- Commit: `1a7bf44`; macOS on Apple M3 and the Lima VM, with other agents' builds and tests running
  at the same time.

## Steps to reproduce

1. Load every core (for example, run the workspace's tests in several target directories at once).
2. `cargo test -p agentrun-vmm-firecracker --test proofs` and
   `cargo test -p agentrun-vmm-cloud-hypervisor --test driver` in a loop.
3. Run the same tests with nothing else running: they pass.

## Expected behavior

Tests are deterministic under load: a bound that exists to catch a VMM that never listens should
not fire for a mock that is merely slow to be scheduled.

## Actual behavior

Intermittent failure with the proof's error `the proof's VMM (...) did not listen on ...`, or the
driver's spawn wait `the socket did not listen within N ms`.

## Logs and evidence

- `crates/vmm/firecracker/src/proofs.rs`: `LISTEN_WAIT = 2 s`; the proof polls the socket every
  5 ms and fails past it.
- In `proofs.rs`'s test, the mock is a `/bin/sh` script that touches a `started` file; a test thread
  polls for that file (up to 10 s), then binds the socket. Under load, the shell start plus the
  thread's poll can exceed the 2 s bound.
- `crates/vmm/driver/src/spawn.rs`: the driver's spawn wait fails with
  `the socket did not listen within {bound} ms`.

## Analysis

Hypothesis: both tests compare a wall-clock bound sized for production against a mock whose
readiness depends on scheduling of a shell process and a polling thread. Not confirmed with a trace.

## Proposed next steps

Give the mock path a bound the test controls (a longer bound, or have the mock bind the socket
itself before the binary is spawned), keeping a separate test for the "never listens" case
(`a_binary_that_never_listens_fails_the_proof`) with its short bound.

## Acceptance criteria

- [x] Both test targets pass 50 consecutive runs while the machine runs another full test suite.
- [x] The "never listens" tests still fail fast.

## Resolution

Reproduced on the development Mac (8 cores) with 16 busy loops running: the Firecracker proofs
failed 20 of 25 runs with `did not listen`; the Cloud Hypervisor driver target passed 25 of 25 (its
fake binds the API socket inside `spawn`, so it never waits on a process).

The hypothesis was wrong. A trace of the mock showed that, when a proof failed, the script had not
run its first line within the 2 s bound while the test's socket was ready. macOS takes long to run
a newly written executable the first time:

```text
6 parallel starts, 30 each   median    max      over 1 s
fresh script each start      0.472 s   1.008 s  1/30
the same script              0.007 s   0.146 s  0/30
```

Every mock wrote a fresh script, so the first run alone used most of the bound, and all of it
under load. `crates/vmm/firecracker/tests/proofs.rs` now writes two scripts once under
`CARGO_TARGET_TMPDIR` (replaced in one rename only where their content changed) and runs each once
before any proof. The listening script records its arguments and links a listener the test bound
before the spawn onto the API socket (`$2`); no test thread polls for the binary any more. The
target's run fell from about 2.5 s to 0.03 s.

After the change, under the same load: Firecracker proofs 0 of 50 failed, Cloud Hypervisor driver
0 of 50 failed. `a_binary_that_never_listens_fails_the_proof` still ends at the binary's exit.
Other tests that write shell scripts race no listen bound and are left as they are.

## References

- `crates/vmm/firecracker/src/proofs.rs`, `crates/vmm/firecracker/tests/proofs.rs`
- `crates/vmm/cloud-hypervisor/tests/driver.rs`, `crates/vmm/driver/src/spawn.rs`
- Commit `68204f7` (start-up proofs)

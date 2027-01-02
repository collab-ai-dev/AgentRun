---
id: 262
title: "The drills name bench programs that this repository does not build"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2]
status: closed
opened: 2026-12-24
closed: 2027-01-02
milestone: none
resolution: "built: a worker tells what it serves, a QUIC peer and client, the guest benches; the 50-guest population waits in 0302"
---

## Summary

The drills named programs of `crates/tools/bench` that did not exist, and the steps that need them did not run.

Built since:

- **A worker's inventory.** A worker tells what it serves on the socket of its metrics (`GET /admissions`), which takes many readers, where its management socket takes one connection and that is the control process's. The network drill and its scripts ask there, so no program of the bench is needed.
- **The transport probes.** `agentrun-bench-quic-transport` is the QUIC peer and its client. What the drill takes into the guest brings its own C library, so the guest's image need not have the host's.
- **The switcher's self-tests.** `scripts/aspace-selftests.sh` builds the programs from the kernel patch and boots a Firecracker guest on them, three times.

- **The guest benches.** `agentrun-bench-guest-paths` has the commands and the transfers in one program. What a confinement costs is measured once one is built (issue 0099).

The benchmark page names more that are not built: slot churn, conntrack, the TAP datapath and the hub's hop; the egress load, whose script `scripts/egress-worker-load.sh` takes the program as an argument; and the TCP relay.

The network drill ran with `--worker-probes` and `--transport-probes` on a KVM host (2027-01-02, kernel 6.8): 638 checks passed and none failed. That host answers no guest's ping, so its 40 echo checks are skipped with that reason. The KVM drill ran the benches of the guest's commands and transfers and the loads on the vsock device.

The population of 50 guests on one worker (`--worker-resources`) has what it needs and did not run: it is a load, and issue 0302 keeps it with the others.

## Proposed next steps

Each program under `crates/tools/bench`.

The cells of 10 and 50 guests, a load that lasts, and every figure that is kept need a host that nothing else uses (`docs/implementation/benchmarks.md`, "Authority").

## Acceptance criteria

- [x] The steps on `scripts/unported-steps.tsv` that name this issue run, but for the population of 50 guests (issue 0302).
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.

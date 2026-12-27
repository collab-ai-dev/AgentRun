---
id: 262
title: "The drills name bench programs that this repository does not build"
type: test-infra
labels: [type/test-infra, area/harness, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`agentrun-bench-egress-inspect` (an egress worker's admissions, read from its management socket), `agentrun-bench-quic-transport` (the QUIC peer and client of the transport probes), `agentrun-bench-guest-confinement`, `-exec` and `-transfer`, and a script that boots the runtime's kernel on the address-space switcher's self-tests. The steps that need them do not run.

The benchmark page names more that are not built: slot churn, conntrack, the TAP datapath and the hub's hop; the egress load, whose script `scripts/egress-worker-load.sh` takes the program as an argument; and the TCP relay.

What the missing steps of the network drill would show is shown in part elsewhere. The acceptance scenarios `r1.isolation.workers-gone` and `r1.isolation.worker-versions` stop the workers under a guest and replace their version, `r1.isolation.own-limits` holds a guest to its limits, and the kernel tests of `crates/runtime/daemon/tests` judge pings, datagrams, connections and live updates over the hub's real rules without a VM. No test loads a worker with 10 or 50 guests, and none reads `cpu.stat` of the workers' units around a burst of creates.

## Proposed next steps

Each program under `crates/tools/bench`, the script under `scripts/`. For the workers' inventory, first a way to read it beside the control process: a worker serves one management connection at a time, so an inspector would wait until the control process is gone. Its metrics socket takes many readers and could answer it.

The cells of 10 and 50 guests, a load that lasts, and every figure that is kept need a host that nothing else uses (`docs/implementation/benchmarks.md`, "Authority").

## Acceptance criteria

- [ ] The steps on `scripts/unported-steps.tsv` that name this issue run.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.

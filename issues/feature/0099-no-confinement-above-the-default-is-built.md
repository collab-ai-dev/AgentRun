---
id: 99
title: "No confinement above the default is built: hardened, sandbox (bubblewrap), deadlines and workspaces are refused, and the SDK cannot ask for one"
type: feature
labels: [type/feature, area/vmm, area/guest, priority/p1]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

The design gives an execution or a session four levels inside the guest: unconfined, `hardened`, `sandbox` (bubblewrap) and, in a sentry guest, `kernel`. The Linux agent builds only the unconfined level. Outside a sentry guest it refuses `hardened` and `sandbox` with `unsupported`. It also builds none of the following: - the system-call filter; - the bubblewrap launch; - a sandbox's deadline; - workspaces. The Rust SDK cannot even ask for a confinement. Running as a user (`run_as`) is built, but no test on a real guest exercises it. The default exec is not affected: - The levels harness's `exec` level measures the same level as sandbox-lab's `sandbox-bench --level exec`: root, unconfined. - So the reported medians are a fair comparison: AgentRun 0.47 ms on Firecracker and 0.40 ms on Cloud Hypervisor; sandbox-lab 0.63 ms and 0.61 ms. - This gap lies outside that comparison. It means the levels above root cannot be measured or compared at all. sandbox-lab's in-guest levels: user 1,036 µs, hardened 1,066 µs, sandbox 3,056 µs.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

No confinement above the default is built: hardened, sandbox (bubblewrap), deadlines and workspaces are refused, and the SDK cannot ask for one.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).

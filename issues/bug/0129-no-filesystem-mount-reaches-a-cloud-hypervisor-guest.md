---
id: 129
title: "No filesystem mount reaches a Cloud Hypervisor guest: the exporter's socket path is too long and the jailed VMM cannot connect to it"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 311ce92, b04c476, d8483c9, 2201fbf and f796490 (a short socket path with a length check, sockets lent to the jailed VMM, a copy restore of shared memory staged for the VMM, the exporter's daemon started again before a restore, a restored device attached once)"
---

## Summary

A virtio-fs mount never reaches a Cloud Hypervisor guest, for three reasons, each observed: 1. The public create refuses a device mount with `live_fs` and without it (the conflict of issue 0119). 2. The exporter's socket is `<run_dir>/virtiofsd/exp-<64 hex>.sock`: 118 bytes under the harness's run directory, past the 107-byte limit of a Unix socket's path. virtiofsd cannot bind it, nothing checks the length, and the error reads "binding its socket did not end within 10s". 3. The jailed VMM cannot connect to a socket that must be the node's own and not writable by its group or others: `vm.boot` answers "vhost-user: can't connect to peer: Permission denied (os error 13)". The design lends the socket; the boot passes a path.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

No filesystem mount reaches a Cloud Hypervisor guest: the exporter's socket path is too long and the jailed VMM cannot connect to it.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 311ce92, b04c476, d8483c9, 2201fbf and f796490 (a short socket path with a length check, sockets lent to the jailed VMM, a copy restore of shared memory staged for the VMM, the exporter's daemon started again before a restore, a restored device attached once).

## Proposed next steps

None: fixed in 311ce92, b04c476, d8483c9, 2201fbf and f796490 (a short socket path with a length check, sockets lent to the jailed VMM, a copy restore of shared memory staged for the VMM, the exporter's daemon started again before a restore, a restored device attached once).

## Acceptance criteria

- [x] Fixed in 311ce92, b04c476, d8483c9, 2201fbf and f796490 (a short socket path with a length check, sockets lent to the jailed VMM, a copy restore of shared memory staged for the VMM, the exporter's daemon started again before a restore, a restored device attached once).

## References

- Found during the cell, mounts and remote-process work.
- Related: issue 0119.
- Fix: `311ce92`, `b04c476`, `d8483c9`, `2201fbf`, `f796490`.

---
id: 164
title: "No scenario restores 1,000 application templates at once from an object origin 30 ms away"
type: test-infra
labels: [type/test-infra, area/harness, area/control-plane, area/guest, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

The release asks for five bursts of 1,000 placed creates of application templates on a node that was pushed them at `head`, `hot` and settled `full`, the origin 30 ms away behind a link sized to its delay: every create usable and no guest hung. `r2.cold-restores` shows less: restores of one small checkpoint, two for each CPU by default, from the origin, from a peer and from the node's own copies, over an origin that is a directory of the host. It says so in its report, and it no longer copies a link's delay from the environment as if it had measured one.

## What is not validated

- The times of the bursts behind a link whose round trip and queue the scenario measured itself.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

`[artifact_storage.origin] kind = "filesystem"` in `crates/tools/bench/tests/acceptance/node.rs`, for every cell node.

## Proposed next steps

- A delay of the store's first bytes: `Link` of `crates/tools/bench/tests/acceptance/link.rs` before the store that `further.40-what-a-restore-asks` runs.
- A release scenario that calls the population runner behind a 30 ms link, measures the round trip through the link itself, and answers that it needs a host where the kit, the link or the machine is absent.

## Acceptance criteria

- [x] The small scenario passes on both VMMs and fails for a build that makes one more request. `further.40-what-a-restore-asks`, 2027-01-02, one restore at each level:

  | Level | Firecracker | Cloud Hypervisor |
  |---|---|---|
  | `head` | 75 pieces, 17.3 MB | 69 pieces, 17.6 MB |
  | `hot` | 1 piece, 48 KB | none |
  | `full` | none | none |

  No piece was sent twice, and no root was asked for. With a node that asks the origin once more after each read that a guest waits for, the scenario fails at `head` and names the 46 pieces that were sent again.
- [ ] The release scenario refuses to run behind a link that it did not measure.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the cell, mounts and remote-process work.
- Scenarios: `r2.cold-restores` (`crates/tools/bench/tests/acceptance/`).
- Related: issue 0134.

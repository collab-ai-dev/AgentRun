---
id: 93
title: "Windows and macOS guests have no node path: a Cloud Hypervisor node cannot be configured for, register, boot or bind a UEFI guest, and no tool prepares or encodes its image"
type: feature
labels: [type/feature, area/vmm, area/guest, area/publication, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

The Windows and macOS agents, their desktop helpers and the Cloud Hypervisor changes for macOS devices are built. The node between them is not. A node file cannot name a UEFI runtime, its firmware or its agent disk. Node registration refuses a whole-disk root. The node never dials the agent's management port, so it sends no `ServiceBootstrap` and no `ServiceResume`. No profile dispatch or registered refusal exists. On the image side, no tool encodes a whole GPT disk or prepares and seals a Windows or macOS image. The Windows and macOS parts of `r4.windows-macos-android` therefore cannot run on a real backend, and `r4.desktops` depends on them.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Windows and macOS guests have no node path: a Cloud Hypervisor node cannot be configured for, register, boot or bind a UEFI guest, and no tool prepares or encodes its image.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] `r4.windows-macos-android` runs on a real backend without a fault naming issue 0093.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.windows-macos-android`, `r4.desktops` (`crates/tools/bench/tests/acceptance/`).

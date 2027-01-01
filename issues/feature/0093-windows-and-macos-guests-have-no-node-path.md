---
id: 93
title: "Windows and macOS guests have never run here: no recipe prepares their images, and no drill proves them on a KVM host"
type: feature
labels: [type/feature, area/guest, area/publication, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

The path of a Windows or macOS guest is built from the image tools to the agent: a node file names the runtime, its firmware and its agent disk; a whole GPT disk is encoded and registered; the node boots it on Cloud Hypervisor, binds its agent on the management port at each new run, and refuses what the profile does not serve. All of that is tested against fakes. What is missing is the image: no script of this repository prepares and seals a Windows disk, or fits OpenCore to a macOS disk and prepares it. So no guest of either system ever booted here, and the Windows and macOS parts of `r4.windows-macos-android` and all of `r4.desktops` did not run on a real backend.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

`docs/guest/windows.md` and `docs/guest/macos.md` give each recipe's inputs, pins and steps; an operator follows them by hand. The agents, the desktop helpers and the accessibility and RDP paths compile and pass their unit tests.

## Proposed solution

1. A script for each system that takes the pinned base disk and gives a sealed raw disk, with a check of its result.
2. A managed drill for each system with the operator's image, that creates, executes, pauses, restores and forks a guest, and kills the control process at each step of a start. Like the Android drills, it reports "not run" where the image or the host is missing.

## Alternatives considered

None.

## Acceptance criteria

- [ ] A prepared Windows image and a prepared macOS image pass their drill on a KVM host.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.windows-macos-android`, `r4.desktops` (`crates/tools/bench/tests/acceptance/`).

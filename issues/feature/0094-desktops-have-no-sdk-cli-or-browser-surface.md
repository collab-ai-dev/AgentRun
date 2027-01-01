---
id: 94
title: "No client was ever run against a desktop: the page, the screen, the pointer and accessibility are tested against fakes"
type: feature
labels: [type/feature, area/guest, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Both sides of desktops are built. The SDK and the CLI open, inspect and close a Windows desktop, tunnel a native RDP client to it, make a browser's link, read the screen, send the pointer, ask for the accessibility tree and collect the Windows diagnostics; the gateway serves its page. Each is tested against a fake node, agent or guest. No image of a desktop guest exists here ([issue 0093](0093-windows-and-macos-guests-have-no-node-path.md)), so none of it met a guest: that Windows PowerShell takes the diagnostics' script from its standard input, that the page's component draws under the gateway's content policy, and that macOS takes the pointer's plan are not shown.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

`r4.desktops` reports "not run", with the reason.

## Proposed solution

Once a prepared image exists, a drill that opens a Windows desktop with a native client and in a browser, reads its screen, clicks, collects the diagnostics, closes it, and forks a guest with an open desktop; and one that reads the screen, clicks and asks for the accessibility tree of a macOS guest.

## Alternatives considered

None.

## Acceptance criteria

- [ ] That drill passes on a KVM host with a Windows and a macOS image.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.desktops` (`crates/tools/bench/tests/acceptance/`).

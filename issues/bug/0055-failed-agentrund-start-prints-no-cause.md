---
id: 55
title: "A failed agentrund start prints only the step that broke; its cause is logged at debug level"
type: bug
labels: [type/bug, area/node, priority/p2]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in 6d913617"
---

## Summary

When the control process fails to start, `agentrund` prints only the outermost layer of the error.
For a component failure that layer is the step's name alone, for example `agentrund: claim the
node's marks`. The cause is printed only by `tracing::debug!`, which the default filter (`info`)
drops. An operator, or the acceptance harness that shows the end of a node's log, cannot tell why
the start failed. The fix is in the working tree (not committed).

## Environment

- Commit: `b6f9ce9` (feat/linuxvm)
- Host: x86_64 bare metal, Ubuntu 26.04; any host

## Steps to reproduce

1. Start two nodes on one host with different node names and the same `network.native.net_uid`
   (for example two real-backend acceptance scenarios that name `node-a` and `node-b` on a host
   with only the `agentrun-net` account).
2. Read the second node's standard error.

## Expected behavior

The refusal's reason: `node node-a holds the same network account`.

## Actual behavior

```text
INFO agentrun_daemon::start: claim the node's marks and install the native policy table process="control" step=11 total=27
agentrund: claim the node's marks
```

The acceptance harness reports `the control process did not serve: ... ended (exit status: 1);
its log ends:` followed by the same line. On the x86_64 host, 36 scenarios failed this way, and
their common cause (issue 0057) could be found only by reading `Claim::decide`.

## Logs and evidence

See above.

## Analysis

`DaemonError::Component` displays only `{what}`, and its source is a `BoxError`. `main` in
`crates/runtime/daemon/src/main.rs` printed `{error}` and logged `{error:?}`, the virtual stack
with every layer's message, at debug level. The other binaries print both
(`crates/data-plane/ingress/src/main.rs`, `crates/control-plane/collector/src/main.rs`).

Fix (working tree): `main` prints `agentrund: {error}` followed by the virtual stack `{error:?}`
on standard error.

## Proposed next steps

1. Commit the fix.

## Acceptance criteria

- [x] A failed start's standard error names its cause.
      (2026-12-08, x86_64: `agentrund --dev` over a node store overwritten with random bytes prints `agentrund: open the node store` and then the virtual stack, whose last layer says the file does not open as a database of the node store and to remove the store)

## Review against sandbox-lab (2026-12-08)

Sandbox-lab's `main` returns `anyhow::Result<()>` (`crates/runtime/sandboxlet/src/main.rs:15`), so Rust prints the
whole cause chain. Verdict: equivalent; the fix prints the same within the snafu rules. Recommendation: commit.

## References

- `crates/runtime/daemon/src/main.rs`, `crates/runtime/daemon/src/error.rs` (`DaemonError::Component`)
- `crates/runtime/daemon/src/native.rs` (the mark claim), `crates/runtime/net/src/marks.rs` (`Claim::decide`)
- Issue 0057

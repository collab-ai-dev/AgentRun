---
id: 308
title: "The node does not tell how a guest's sentry ended: a panic counts as any other end"
type: feature
labels: [type/feature, area/sentry, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 17e159a6"
---

## Summary

A sentry that ends takes every process of its sandbox with it. The guest's agent sees that the connection ended and ends each execution with exit code 137 and one reason, "the sentry ended". Whether the sentry panicked, met a fault, made a call that its own filter refuses, or was ended by the kernel for memory is in its log alone.

## Motivation

One panic in the sentry's code can end many sandboxes, at the same line each time. An operator has to see that from a counter, and not from a tenant's report.

## Current behavior

- A panic ends the sentry with status 134 and leaves a `panic` record with the file and the line (`crates/sentry/sentry/src/linux/start.rs`). The waiting parent writes `sentry ended` with the code or the signal (`crates/sentry/sentry/src/linux/waiter.rs`).
- The agent stops the process group and does not read the parent's status (`finish` in `crates/guest/linux-agent/src/sentry/mod.rs`).
- The node reads the log of those sandboxes only whose create asked for diagnostics, so a count made from the log would miss the others.

## Proposed solution

- The agent reads the status of the sentry's parent when it ends one, and tells the node with the ends of the processes: `panic` (134), `refused_call` (`SIGSYS`), `fault` (`SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE`), `killed` (`SIGKILL`), `exit`.
- The node counts the ends by that kind and logs a panic with its location, never with the text of the panic.
- A rule of alerting: a panic at one location in two sandboxes within an hour.

## Alternatives considered

Count from the log that the node drains: it covers only the sandboxes with diagnostics.

## Acceptance criteria

- [x] A sentry that panics, one that is killed and one that its filter ends are counted apart, with and without diagnostics.
- [x] The node's log names the file and the line of a panic.

## References

- `docs/sentry/confinement.md`, "The log"
- `docs/sentry/integration.md`, the table of failures

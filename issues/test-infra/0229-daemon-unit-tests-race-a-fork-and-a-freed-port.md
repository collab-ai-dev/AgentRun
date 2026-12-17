---
id: 229
title: "Two daemon unit tests fail now and then on Linux: a fake binary another test's fork holds open for writing, and a freed port a test beside it takes"
type: test-infra
labels: [type/test-infra, area/node, area/harness, priority/p3]
status: closed
opened: 2026-12-17
milestone: none
closed: 2026-12-17
resolution: fixed on feat/align; on main since 3d02b73 (the fake binary's exec retries ETXTBSY, the port test tries another freed port)
---

## Summary

On the lab host, `cargo test -p agentrun-daemon --lib` failed once in about six runs, on a test that
passes alone, as it does at `50f1417e`. Two races:

- A test writes a fake binary and executes it. Another test's fork, made while the file was still open for writing,
  holds that descriptor until its own exec, so an exec meanwhile fails with `ETXTBSY`.
- A test frees a port and binds it again; a test running beside it can take the freed port first.

## Restored from feat/align

This record was issue 0194 on feat/align (`d520c429`), done there. The rebuild of feat/align onto main (`3d02b73`)
dropped the file, and another branch has since taken its number, so it is restored here as 0229. Only the record's
opening line survived; the two races are rebuilt from the title and main's tests.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fixes. `crates/runtime/daemon/src/backend.test.rs` runs a fake
binary until one exec succeeds (10 s at most, on `ETXTBSY`), and `crates/runtime/daemon/src/control.test.rs` tries
another freed port when one was taken, eight times at most.

## What is not validated

Nothing now.

## Current environment and why it falls short

Seen on the lab host's Linux under a whole-crate run; a test run alone passes.

## Required environment

Linux, `cargo test -p agentrun-daemon --lib` with the default test threads.

## Evidence

One failure in about six runs on the lab host, on a test that passes alone.

## Proposed next steps

None.

## Acceptance criteria

- [x] `cargo test -p agentrun-daemon --lib` passes repeatedly on Linux.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Code: `crates/runtime/daemon/src/backend.test.rs`, `crates/runtime/daemon/src/control.test.rs`.

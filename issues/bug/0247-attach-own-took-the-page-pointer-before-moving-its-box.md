---
id: 247
title: "attach_own took the thread page's pointer before moving its box into place"
type: bug
labels: [type/bug, area/sentry, priority/p1]
status: closed
opened: 2026-12-19
milestone: S10
closed: 2026-12-19
resolution: "fixed in the commit that adds this file (the pointer is taken from the box in PAGE)"
---

## Summary

`attach_own` in `crates/sentry/sentry/src/linux/space.rs` took a raw pointer from a freshly made `Box` and then
moved the box into the thread-local `PAGE`. Under Stacked Borrows the move retags the box and invalidates the
pointer taken before it, so the later `&*ptr` relied on a pointer of invalid provenance.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`. Miri is not installed on the development host.

## Steps to reproduce

Code reading (cold path: `LinuxSpace::enter` on a thread with no page yet).

## Expected behavior

The pointer is derived from the value in its final place, with its provenance and lifetime stated.

## Actual behavior

The pointer predated the move.

## Logs and evidence

None beyond the code; `attach_own` cannot run under Miri without a test double (device ioctls).

## Analysis

Provenance only; the address was the same, so no run showed it.

## Fix

The pointer is taken inside `PAGE.with` from the box after `insert`; the SAFETY comment states that it comes from
the box in this thread's `PAGE`, that nothing moves or retags it afterwards, and that it lives until
`forget_thread`, which nulls `OWN` before dropping the box.

## Proposed next steps

Run Miri on the pure-logic tests where it can run (pool `pick`, canonical addresses, cpath) once installed.

## Acceptance criteria

- [x] `cargo test -p agentrun-sentry` and clippy pass.

## References

- `crates/sentry/sentry/src/linux/space.rs` (`attach_own`, `own_page`, `forget_thread`)

---
id: 228
title: "A directory with a mount below it cannot be renamed"
type: bug
labels: [type/bug, area/sentry, priority/p3]
status: closed
opened: 2026-12-19
milestone: S10
closed: 2026-12-19
resolution: "by design: recorded as a known difference with its reason in the commit that adds this file"
---

## Summary

The sentry answers `EBUSY` to a rename of a directory that has a mount somewhere below it. Linux refuses only a rename
of a mount point itself; a directory above one may be renamed.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`; seen in a unit test of `agentrun-sentry-kernel` (test host).

## Steps to reproduce

1. A directory `/a` with a bind mounted at `/a/b/m`.
2. `rename("/a", "/c")`.

## Expected behavior

As Linux: the rename succeeds and the mount moves with its parent (it is now at `/c/b/m`).

## Actual behavior

`EBUSY`.

## Logs and evidence

Found while writing `fs::path::tests::a_trailing_slash_the_view_refuses_takes_the_walks_answer`.

## Analysis

Located: `fs/names.rs`, the rename's busy check (`view.mount_at_or_below(&op.path())`). The design asks for it ("a
name that moves is busy too when a mount lies below it: the view names mounts by path, so the mounts would stay
behind"), but its Known-differences table had no row for it.

## Fix

None in code: the Known-differences row of `docs/sentry/files-and-paths.md` states the deviation and its reason.

## Proposed next steps

Moving the mounts' paths with a renamed directory would make the rename a view change as well as a host one; build
it only if a workload needs it.

## Acceptance criteria

- [x] A design row of the deviation with its reason (`docs/sentry/files-and-paths.md`, Known differences).

## References

- `crates/sentry/sentry-kernel/src/fs/` (rename and the view's mount places); issue 0227

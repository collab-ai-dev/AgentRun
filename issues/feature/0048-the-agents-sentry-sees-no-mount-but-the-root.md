---
id: 48
title: "The agent's sentry sees no mount but the tenant's root: the view is never synchronized"
type: feature
labels: [type/feature, area/guest, area/sentry, priority/p2]
status: open
opened: 2026-12-06
milestone: M10
---

## Summary

`docs/sentry/integration.md` ("Start", step 11, and "Mounts") has the agent synchronize the
sentry's view of the mounts: at each start, and after every request that changes mounts. Every
mount at or below the tenant tree but `/` enters the sentry through `AddBind`, and leaves it
through `RemoveBind` before the agent unmounts it. Issue 0013 built the agent's own sentry (its
start, its end, executions and sessions in it, diagnostics and the watchdog), but not the view. The
sentry therefore sees only the tenant tree's root, passed to it as `--bind-fd <root> /`.

## Current behavior

- `crates/guest/linux-agent/src/sentry/system.rs` makes the bind point (`<n>/mounts`, shared) and
  the stage, and an end detaches both. Nothing binds a mount into them, and no request sends
  `AddBind`, `RemoveBind` or `Holders`. The sentry side of those requests is built
  (`crates/sentry/sentry/src/control/session.rs`).
- A block, NFS or virtio-fs mount, a toolkit, an export or a filesystem the node asks for after
  the start is not seen by a process in the sentry. Neither is one present at the start.
- An unmount does not release the sentry's copy first, so the strict unmount's meaning (busy while
  a tenant holds a file) does not hold in a sentry guest.

## Proposed solution

1. The view: parse the agent's `mountinfo` at and below the tenant tree, keyed by tenant path,
   leaving out the kernel's pseudo filesystems. The last line of a path wins.
2. Synchronize under the view's lock, at the start and after each mount-changing request:
   - a path that is gone leaves (`RemoveBind`, then a detached unmount);
   - a new or changed path enters: bind it in the stage, remount it with its flags, move it below
     the bind point, then `AddBind`.
   A failure answers a retryable internal error.
3. The strict release: before a disk, NFS or virtio-fs unmount, `RemoveBind` and a strict unmount
   of the sentry's copy. On `EBUSY`, put the copy back and answer busy, naming the holders
   (`Holders`).

## Acceptance criteria

- [ ] A mount present at the sentry's start, and one made after it, are both seen by a process in
      the sentry, with the flags its `mountinfo` line has.
- [ ] An unmount removes the sentry's copy first; a tenant holding a file of it makes a strict
      unmount answer busy, with its holders named.

## References

- `docs/sentry/integration.md` ("Start", "Mounts")
- `docs/sentry/confinement.md` ("The server")
- Issue 0013 (the agent's own sentry)

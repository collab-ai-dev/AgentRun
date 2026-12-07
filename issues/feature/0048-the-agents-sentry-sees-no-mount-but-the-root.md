---
id: 48
title: "The agent's sentry sees no mount but the tenant's root: the view is never synchronized"
type: feature
labels: [type/feature, area/guest, area/sentry, priority/p2]
status: closed
opened: 2026-12-06
closed: 2026-12-07
resolution: fixed in 330681c; the drills in a real sentry guest move to issue 0017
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

- [x] A mount present at the sentry's start, and one made after it, are both seen by a process in
      the sentry, with the flags its `mountinfo` line has.
- [x] An unmount removes the sentry's copy first; a tenant holding a file of it makes a strict
      unmount answer busy, with its holders named.

## Resolution

- `330681c`, in `crates/guest/linux-agent/src/sentry/`:
  - `view.rs` reads the agent's `mountinfo` below the tenant tree, by tenant path, less the kernel's pseudo filesystems.
    A mount over a mount sits on the one it covers. What entered is kept for each path as a stack of binds, mirroring the
    sentry, where `AddBind` stacks and `RemoveBind` takes the top one.
  - A synchronization runs under the view's lock. First, binds leave from the top of their path, the deepest first: a
    path that is gone, or whose mount is gone from the table. Then new mounts enter, the shallowest first. Each is bound
    in the stage, made private, remounted `nodev,nosuid` with the flags of its line, moved below the bind point, then
    named in `AddBind`, and the covered bind is detached.
  - Each start synchronizes before its first process, and a start whose view fails ends. Every mount-changing request
    synchronizes after it. A view that did not follow fails a request that succeeded, with a retryable error.
  - A disk, NFS or virtio-fs unmount releases the sentry's copy strictly first: `RemoveBind`, then a strict unmount of
    the bind. Where a tenant holds a file of it, the copy goes back and the unmount answers busy, naming the holders from
    `Holders`. Detach paths release detached.
- Issue 0050 was built with it: the view only sees a mount that lands in the tree.
- Tests: the view's stacking and plan, and the agent against a fake sentry over the real control channel (a mount at the
  start and after it, a mount over a mount, a strict release a tenant holds, a start whose view fails). On the Lima VM,
  as root in a mount namespace of their own, the kernel's binds: their flags, busy and detach. Added to
  `scripts/privileged-tests.sh`.
- Not run: the drills in a real sentry guest, which need the switcher kernel. They are recorded in issue 0017.
- Readings, in `docs/decisions/open-questions-vmm-guest.md` ("The agent's own sentry").

## References

- `docs/sentry/integration.md` ("Start", "Mounts")
- `docs/sentry/confinement.md` ("The server")
- Issue 0013 (the agent's own sentry)

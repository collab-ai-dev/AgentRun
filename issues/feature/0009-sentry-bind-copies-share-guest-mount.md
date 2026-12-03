---
id: 9
title: "Sentry: let a bind copy with its source's flags share the source's guest mount"
type: feature
labels: [type/feature, area/sentry, priority/p3]
status: open
opened: 2026-12-04
milestone: S5
---

## Summary

Each copy of a real directory mount the sentry makes (a bind, and every mount below the source of
a recursive bind) takes a guest mount of its own through one broker call. A recursive bind
therefore costs one host mount and one broker round trip per mount below its source. gVisor's
`MountTest.MaxRecursiveBind` (65,536 copies) takes more than 200 s under the sentry against 0.35 s
on Linux, and is killed at the case's timeout. Open design question: should a copy whose flags
equal its source's share the source's guest mount, taking its own only when a remount changes its
flags (as an `ENODEV` copy already shares the root)?

## Motivation

- One `mount --rbind` of a deep tree in a container (common in OCI runtimes and build tools) costs
  a broker call per submount; the case shows a ~600x gap to native.
- Every guest mount is also a host kernel object held for the sandbox's life (density).

## Current behavior

`crates/sentry/sentry-kernel/src/fs/mount.rs`: `copy_mount` makes a copy of a real directory
mount by the broker (an `ENODEV` answer shares the root); `bind(.., rec)` walks the source's
submounts and copies each one.

Measured in the gVisor regression run on the switcher kernel under TCG:

```text
mount_test  MountTest.MaxRecursiveBind  status 137   (killed at the case's timeout; gVisor regression run, sample x1)
native Linux under TCG: 0.35 s; sentry: > 200 s (most of it in the copies)
```

## Proposed solution

Share the source's guest mount for a copy whose mount flags equal the source's; materialize a
guest mount of the copy's own on the first remount that changes its flags (copy on remount). The
question is recorded in `docs/decisions/open-questions.md`, "The cost of a recursive bind's copies";
it is answered there before the code changes.

## Alternatives considered

- Batch the copies of one recursive bind into one broker call: reduces round trips, keeps one host
  mount per copy.
- Keep the behavior and list the case as a known failure (cost only).

## Acceptance criteria

- [ ] The open question is answered in the design.
- [ ] `MountTest.MaxRecursiveBind` passes within the case's timeout under TCG, and its time is
      within the sentry's cost budget against native on a real switcher host.
- [ ] Remount semantics of the copies (flags, propagation) stay as gVisor's mount tests expect.

## References

- `crates/sentry/sentry-kernel/src/fs/mount.rs` (`copy_mount`, `bind`), `crates/sentry/sentry-kernel/src/fs/mounts.rs`
- `docs/decisions/open-questions.md`: "The cost of a recursive bind's copies"
- `docs/sentry/files-and-paths.md`, `docs/sentry/costs.md`, `docs/sentry/known-failures/gvisor-syscalls.tsv`

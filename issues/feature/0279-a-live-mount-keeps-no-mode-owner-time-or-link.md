---
id: 279
title: "A live mount keeps no mode, owner, time or link past its server"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-28
closed: 2026-12-28
milestone: none
resolution: "fixed: an object's metadata says mode, owner and times, and a symbolic link is an object"
---

## Summary

`chmod`, `chown` and `utimes` on a live mount hold until its server ends. A new server, after a pause for example, shows every file with the provider's default mode, owned by root. Links are refused.

## Motivation

A script that was made executable is not after a resume, with no error at the time of the change. Package managers that make links fail on the mount.

## Current behavior

- `mounts.providers.<name>.file_mode` sets the mode of every file that a store holds.
- `SYMLINK`, `LINK` and `MKNOD` answer `EPERM`.

## Proposed solution

Keep mode, owner and time in the object's metadata, sent with each upload; send a change of them alone as a copy of the object onto itself, under the condition that it is still the same version. Read them with a `HEAD` at a file's first use. A symbolic link is an object whose metadata names its type.

## Alternatives considered

- One object with the attributes of a whole directory: two writers of the directory would replace each other's.

## Acceptance criteria

- [x] After `chmod 0750`, `touch -d`, `ln -s`, a pause and a resume on another node, `stat` and `readlink` answer the same.
- [x] A program that writes the objects itself sees names that other tools use for them.

## References

- `docs/node/mounts.md`, section "The mount server".
- `crates/runtime/mount-server/src/nfs.rs`.

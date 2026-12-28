---
id: 277
title: "A live mount lists its whole prefix before it serves"
type: feature
labels: [type/feature, area/node, priority/p2]
status: closed
opened: 2026-12-28
closed: 2026-12-28
milestone: none
resolution: "fixed: a mount starts with two requests at most, lists a directory at its first use and forgets what nobody asks for"
---

## Summary

The mount server lists every object below a mount's prefix before the mount is ready, and keeps all of them in memory. The time of a create, a take or a resume grows with the volume.

## Motivation

A listing has 1,000 keys to a page and the pages come one after the other. At 50 ms for a page, a volume of 600,000 objects takes the 30 s that an acquire has (an estimate, not measured). Such a volume cannot be mounted.

## Current behavior

- A volume holds at most 1,000,000 files and directories; a larger prefix is refused as `invalid_request`.
- A start that takes longer than its caller waits is ended by a release, and leaves nothing.
- The prefix is listed again every 30 s while the guest asks something, unless the volume is `exclusive`.

## Proposed solution

Start with one request that proves the endpoint, the bucket and the credential. List a directory (`delimiter=/`) at its first use, and keep the listing for a time that follows the mount's access. Forget a listed directory that owes the store nothing when memory is short.

## Alternatives considered

- Pages in parallel: a listing's next page is known only from the one before, unless the key space is split by guesses.

## Acceptance criteria

- [x] A mount of a prefix with 1,000,000 objects is ready after at most two requests to the store.
- [x] A rename and a removal of a directory that was never listed do what they do for one that was.

## References

- `docs/node/mounts.md`, section "The mount server".
- `crates/runtime/mount-server/src/volume.rs`, `Volume::open`.

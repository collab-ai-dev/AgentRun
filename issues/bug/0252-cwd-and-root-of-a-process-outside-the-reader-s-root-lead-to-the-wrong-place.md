---
id: 252
title: "Following cwd or root of a process outside the reader's root walks the shown text"
type: bug
labels: [type/bug, area/sentry, priority/p3]
status: closed
opened: 2026-12-19
milestone: S10
closed: 2026-12-19
resolution: "fixed in the commit that adds this file (cwd and root are magic links of the whole place, as exe)"
---

## Summary

`/proc/<pid>/cwd` and `/proc/<pid>/root` are plain links holding the text the reader is shown. When that place lies
outside the reader's root, following the link walks the shown text from the reader's root and reaches another place,
where Linux reaches the directory itself (`nd_jump_link`). `/proc/<pid>/exe` already keeps the whole path and
leads to the image.

## Environment

- Branch `feat/sentryreview` on main `d64df7e6`; reading of `pseudo/trees.rs` and `fs/mount.rs`.

## Steps to reproduce

1. Process A in `/`, its working directory `/srv/x`.
2. Process B chrooted to `/jail` opens `/proc/<A>/cwd/f`.

## Expected behavior

As Linux: B reaches `/srv/x/f`.

## Actual behavior

B walks the shown text below `/jail`.

## Logs and evidence

It was recorded as a known difference in `docs/sentry/io-and-pseudo-files.md`; the row is gone with the fix.

## Analysis

The links held the text the reader is shown (`Node::Link`), so a walk through them started again from the reader's
root. `exe` is a magic link of the whole place, read below the reader's root and followed from the place itself.

## Fix

`cwd` and `root` are magic links of the whole view path, as `exe` (`pseudo/trees.rs`). readlink still shows the place
below the reader's root (whole where the root does not reach it); a walk goes on from the place itself, which also
holds for a place in a detached tree; lstat answers size 0, as Linux; `RESOLVE_NO_MAGICLINKS` refuses them, as
Linux's `nd_jump_link`. `fs/mount.rs` needed no change: a mount call walks through the magic link to the place.

## Proposed next steps

None.

## Acceptance criteria

- [x] `fs::cwd::tests::the_place_links_of_a_reader_below_a_root_read_from_it_and_lead_to_the_places_themselves`:
  a working directory outside the reader's root reads whole, has size 0 and leads to the place, not to the decoy
  below the root (fails on the previous code); below the root `cwd` and `root` read from it and lead to the same
  places.
- [x] The design row of `cwd` and `root` and its Known-differences rows say so.

## References

- `crates/sentry/sentry-kernel/src/pseudo/trees.rs`, `fs/mount.rs`; issue 0250

---
id: 38
title: "A simulated migration with rounds never publishes its held capture on a filesystem that shows no holes"
type: bug
labels: [type/bug, area/node, area/publication, platform/macos, priority/p1]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in f2f7d33
milestone: M3
---

## Summary

Since issue 0032, a held capture after rounds is encoded as a diff over the rounds' chain before
any plan that takes its file whole. On the simulated backend this never succeeds on macOS, so
`r3.migration.running`, `r3.evacuation` and `v18.unknown-transfer-commit` time out, and
`cargo test --workspace` fails there.

## Environment

- `feat/flat` at `ad733e8` (and the same at every commit since 0032's `134d448`).
- macOS (APFS), simulated backend, the acceptance suite of `verify.py`'s `tests` gate.

## Steps to reproduce

```sh
cargo test -p agentrun-bench --test acceptance -- r3.migration.running
```

## Expected behavior

The source publishes the held capture, the target restores it, and the source empties.

## Actual behavior

`the source empties and the target runs: not within 40000 ms`. The archive's step fails again
and again: first with `holds no diff over its rounds`, the simulated backend having written the
image the node asked; with that fixed, with `a generation over a filesystem that shows no holes`.

## Analysis

- Issue 0032 made Firecracker write a held capture after rounds as a diff whatever form was
  asked, but not the simulated backend, which wrote an image. `memory_diff_layout` answered none.
- The stop's encode passed no owned runs, so the generation owned its file's data runs, which only
  a filesystem that shows holes page by page can say; the publication refuses it elsewhere.
  Rounds had the same limit and were given `round.owned`, which the stop never read.

## Proposed solution

1. The simulated backend writes a held capture after rounds as a diff and names the runs it wrote
   in `round.owned` beside it.
2. The publication's stop encode reads `round.owned` from the capture's directory, as a round's
   encode does.

## Acceptance criteria

- [x] A stop whose capture names its runs owns them alone, on any filesystem (publication test).
- [x] The simulated held capture after rounds is a diff that names its runs (backend test).
- [x] The three scenarios pass on macOS.

## Resolution

Both parts are built; the reading is in `docs/decisions/open-questions-mobility.md` ("What the
stop over the rounds owns"). The three scenarios pass on macOS.

## References

- `crates/runtime/publication/src/rounds.rs` (`encode_stop`)
- `crates/vmm/simulated/src/backend.rs` (`capture`), `crates/vmm/simulated/src/checkpoint.rs`
- Issue 0032

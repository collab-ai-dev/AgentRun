---
id: 185
title: "A terminal's stat by descriptor named a device its path does not"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a pty side's fstat answers the device and inode of its path)"
---

## Summary

`os.ttyname(fd)` failed for both sides of a pty under the sentry: `ENOTTY` for the master, `ENODEV` for the
slave. The link text of `/proc/self/fd/N` (`/dev/ptmx`, `/dev/pts/0`) and `st_rdev` were right; only `st_dev`
(and the master's `st_ino`) differed from a stat of the path. The Node.js harness calls `os.ttyname(child_fd)`
before each `pseudo-tty` test, so all 28 of them failed.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the Node.js runtime suite under the sentry: every `pseudo-tty/` test fails.
2. Or a Python probe: open a pty pair and call `os.ttyname` on each descriptor.

## Expected behavior

glibc's `ttyname(fd)` checks `isatty`, reads `/proc/self/fd/N`, stats that name and accepts it only if
`st_dev`, `st_ino` (and `st_rdev`) equal those of `fstat(fd)` (`is_mytty`). In Linux a slave's open file is the
devpts inode (the instance's device, inode index + 3), and a master opened through `/dev/ptmx` keeps the inode
of the `/dev/ptmx` it was opened through. So `fstat(fd)` equals `stat(readlink("/proc/self/fd/N"))` in
`(dev, ino)`, with the numbering of `docs/sentry/io-and-pseudo-files.md` "/proc".

## Actual behavior

`ttyname` answered `ENOTTY` for the master and `ENODEV` for the slave. Node.js `pseudo-tty/`: 0 of 28 passed.

## Logs and evidence

None kept beyond the counts above. The probe showed the link text and `st_rdev` as native; only `st_dev`
differed.

## Analysis

`PtySide::stat` (`pseudo/pty.rs`) built its answer from `Stat::default()`, setting `ino` and `rdev` but leaving
`dev` at 0. A stat of the node's path, through `pseudo::trees::stat_of`, answers the devpts instance's device for
`/dev/pts/N` and the `/dev` tree's device for `/dev/ptmx`. The master answered `ino: 2` (the devpts ptmx inode)
where the path `/dev/ptmx` has the FNV inode of `/dev/ptmx`. The side could not compute the instance's device
either: `Devpts` did not record the number its registry gave it.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `pseudo/pty.rs`: `Devpts` gains `number: u32` (the first instance is 0; each instance's tree takes the number
   its mount was given). `Devpts::new(number, options, hangups)` takes it, and `Devpts::number()` reads it.
2. `pseudo/devpts.rs`, `Instances::make`: under the `made` lock, pick the number first (skip 0 and numbers still
   in use, forgetting dead `Weak`s first), then build `Devpts::new(n, ...)`, so the instance records its number.
3. `pseudo/mod.rs`, `KernelPart::new`: the first instance is `Devpts::new(0, Options::first(), ...)`.
4. `pseudo/trees.rs`: `const DEVPTS_INSTANCES: u32 = 0xE0`, used by `tree_dev` in place of the literal; new
   `pts_identity(instance, index) -> (u64, u64)` and `ptmx_identity() -> (u64, u64)`, the single source of the
   identity a stat of the path answers.
5. `PtySide::stat`: the master takes `ptmx_identity()`; the slave takes
   `pts_identity(self.devpts.upgrade().map_or(0, |d| d.number()), self.terminal.index())`.

Tests:

- `pseudo::pty::tests::a_terminals_stat_names_its_node_as_its_path_does` (new): opens a pair, `FSTAT`s each
  descriptor and compares `(dev, ino)` with `stat_of` of `Tree::Devpts(0)` `/<n>` (slave) and `Tree::Dev`
  `/ptmx` (master).
- `pseudo::pty::tests::devpts_options` passes the new number argument (`Devpts::new(1, ...)`).

Pitfalls:

- A master opened through a devpts instance's own `ptmx` (`/dev/pts/ptmx`, inode 2 of the instance) still
  reports `/dev/ptmx`'s identity, where Linux reports the devpts inode. The commit accepts this.
- An unattributed hunk applies the same rule to other tree files: `pseudo::trees::device_identity(name)` gives
  `/dev/null`, `zero`, `full`, `random` and `urandom` an `fstat` equal to their path's, and `ProcMem::with_stat`
  does the same for `/proc/<pid>/mem` (test `pseudo::dev::tests::an_open_file_of_a_tree_has_the_identity_of_its_node`).
  No issue narrates it.
- Two doc comments moved during the edit (that of `devpts_instance_of` now sits above `pts_identity`, "The stat of
  a node." above `dir_owner`); harmless, put them back when re-implementing.

## Proposed next steps

None: fixed. The `/dev/pts/ptmx` master's identity stays a known gap (above).

## Acceptance criteria

- [x] The probe: `ttyname` answers `/dev/ptmx` and `/dev/pts/0`, as native does.
- [x] Node.js `pseudo-tty/`: 28 of 28 pass (0 before).

## References

- Code: `crates/sentry/sentry-kernel/src/pseudo/pty.rs` (`Devpts`, `PtySide::stat`),
  `crates/sentry/sentry-kernel/src/pseudo/devpts.rs` (`Instances::make`),
  `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`tree_dev`, `pts_identity`, `ptmx_identity`,
  `device_identity`), `crates/sentry/sentry-kernel/src/pseudo/mod.rs` (`KernelPart::new`).
- Design: `docs/sentry/io-and-pseudo-files.md` ("/proc", "Terminals").
- Related: issue 0188 (devpts xattrs, which relies on the slave's devpts device), issue 0189 (the umbrella of
  census and runtime differences), issue 0210 (the regression's runner).

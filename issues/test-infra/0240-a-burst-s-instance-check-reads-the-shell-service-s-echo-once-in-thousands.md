---
id: 240
title: "r1.burst.1000's instance check failed once in about 6,000 reads: the image's shell service answered its terminal's echo along with the output"
type: test-infra
labels: [type/test-infra, area/harness, area/guest, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-13
milestone: none
closed: 2026-12-17
resolution: fixed in 3d02b73 (the instance mark is read through the agent's exec, not the shell service, and read twice before a fault) and in 7569e55 (the usable probe through the image's shell service takes the answer's own line among the output's lines, with the terminal's control sequences removed, so an echo beside the output passes); the lab check, `r1.burst.1000` on Firecracker over a full run, is carried by issue 0235
---

## Summary

`r1.burst.1000` failed on Firecracker in the full acceptance (run `al4`, tag `-t`), only because of its instance check: one read
in about 6,000 came back from the image's shell service with its terminal's echo along with the command's output, and the check
did not parse it. Every create of the run was usable.

## What is not validated

While the check read the shell service's answer as the bare output, a burst's per-guest checks (each guest's own mark, and its
application's answer) could fail on an answer that was right, so a red `r1.burst.1000` did not show a fault of the node. sandbox-lab's
application burst reads through the same shell service (`POST /v1/shell/exec` on the image's gateway), so a scenario that follows
it takes that channel and must read its answer as a terminal gives it.

## Current environment and why it falls short

The development Mac runs only the simulated backend, with no application images and no shell service; the echo shows only with a
real image's terminal, and only now and then (once in about 6,000 reads).

## Required environment

The x86_64 KVM acceptance host with the application kit (twenty application templates over one base image).

## Evidence

| Run | Backend | Result |
|---|---|---|
| feat/align `al4` `-t`, 2026-12-13 | Cloud Hypervisor | passed: 1,000 created, 1,000 usable |
| feat/align `al4` `-t`, 2026-12-13 | Firecracker | failed on the instance check alone: one read in about 6,000 answered the terminal's echo with the output; every create usable |

The located cause: the check took the shell service's output as the command's whole answer. A terminal may echo the command
before its output, and may wrap either in control sequences, so the answer's line is one line among others.

Main (`3d02b73`) took the instance check off that channel: each guest's mark is written and read back through the agent's exec
(`steps::exec`), which answers the command's own output, and a read that does not parse is read again before it counts as a fault.
7569e55 follows sandbox-lab's usable probe through the shell service again (`app::shell`, the command `echo $((6 * 7))`), and
`shell_answered` passes when the service answered `success`, an exit code of 0 (or a completed status), and any line of the
output that is exactly `42` once the terminal's CSI and OSC sequences (an OSC sequence ends at BEL or at the string terminator,
`ESC \`) and other control characters are removed; the mark is read with `cat` through the agent's exec, exactly one line, twice
at most. `app::self_check`, which `r1.burst.1000` runs first on any backend (the simulated one included), passes answers with the
command's echo, CRLF line ends, CSI sequences, OSC titles ended by BEL, by `ESC \` or by the 8-bit terminator, and a completed
status that names no exit code; it refuses the echo alone, `420`, an OSC sequence left open, an exit code of 1, `success` false
and an answer that is not JSON.

## Proposed next steps

- Run `r1.burst.1000` on Firecracker over a full run on the lab host (the open criterion).

## Acceptance criteria

- [x] The instance mark is read through the agent's exec and read again before a fault.
- [x] The shell service's answer passes with the command's echo beside its output (`app::self_check`).
- [ ] `r1.burst.1000` on Firecracker reads every guest's mark and usable answer over a full run.

## References

- Code: `crates/tools/bench/tests/acceptance/burst.rs`, `crates/tools/bench/tests/acceptance/burst/app.rs` (`shell`,
  `shell_answered`, `unescaped`, `self_check`, `read_mark`, `parse_mark`).
- Scenarios: `r1.burst.1000`.
- Related: issues 0235, 0238.
- Found during the alignment work on feat/align, where it was issue 0205; restored on 2026-12-17 under its new number.

---
id: 3
title: "An in-place resume with restart_application answers application_start: restored"
type: bug
labels: [type/bug, area/node, priority/p2]
status: closed
opened: 2026-12-04
milestone: M3
closed: 2026-12-05
resolution: fixed in the commit after 3530fe3 (the node API stamps a restarted application on resumes and their replays)
---

## Summary

A resume on the node that holds the paused sandbox (not an archived resume) with
`restart_application: true` restarts the application but answers `application_start: restored`.
The archived path stamps `Started` when it restarted the application; the in-place path does not.

## Environment

- Commit: `1a7bf44` (`implementation`); any host (logic bug).

## Steps to reproduce

1. Create a sandbox from a template with an application, pause it with memory, keep it on the node.
2. `POST` the node's resume with `restart_application: true` (`NodeResumeRequest`).
3. Read `application_start` in the ready answer.

## Expected behavior

`application_start: started`, as the archived restore answers when it replaced the application
(`docs/decisions/open-questions.md`, "An archived restore that restarts the application").

## Actual behavior

`application_start: restored`.

## Logs and evidence

- `crates/runtime/node-api/src/control.rs`, `fn resume`: builds `ResumeRequest { restart_application, .. }`
  and answers through `ready_verb`, which returns `resume_ready(..)` unchanged.
- `crates/runtime/node-api/src/record.rs`, `fn resume_ready`: `application_start` is `Started` only
  for a disks-alone (cold boot) resume, else `Restored`.
- The archived restore in the same file overrides it:

```rust
if restart_application {
    // The restore replaced the application, which a ready guest started anew.
    ready.application_start = internal::ApplicationStart::Started;
}
```

## Analysis

The override was added to the archived path only (`bf7ee00`, "Restores and archived resumes restart
the application"). The in-place path also needs it; the replay branch of `resume`
(`archived_replay`) should answer the same value for a replay.

## Proposed next steps

Stamp `Started` in `resume` when `restart_application` was asked and the engine restarted it, and
on its replay; add a node-api test.

## Acceptance criteria

- [x] An in-place resume with `restart_application: true` answers `application_start: started`,
      first time and on replay.
- [x] Without the flag it still answers `restored`.

## Resolution

`crates/runtime/node-api/src/control.rs`: `ready_verb` takes whether the verb replaced the
application, and `restarted_ready` stamps `application_start: started` where it did. The in-place
resume passes its `restart_application`, its archived replay answers the same, and the archived
restore uses the same helper. The engine replaces the application whenever the flag is set and the
resume ends running, or cold-boots it, which starts it too, so the flag alone decides the answer.

A replay sends the replacement again under the same key (`<operation>:application`); the guest
answers a repeated key from its idempotency store (`crates/guest/agent-state/src/idempotency.rs`),
so nothing restarts twice. The node API's fake guest does not model that store.

Tests: `a_resume_that_restarts_the_application_answers_it_started_and_replays_so` and the
`restored` assertions added to `pause_then_resume_answers_ready_and_replays`
(`crates/runtime/node-api/tests/control.rs`).

## References

- `crates/runtime/node-api/src/control.rs` (`resume`, `ready_verb`, archived restore handler)
- `crates/runtime/node-api/src/record.rs` (`resume_ready`)
- Commit `bf7ee00`; `docs/lifecycle/pause-resume.md`, `docs/contracts/node-control.md`
